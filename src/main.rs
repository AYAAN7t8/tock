//! Thock for Windows: mechanical keyboard sounds, synthesized live, from the system tray.
//! No window and no UI framework: a tray icon, a native menu, two low-level input hooks
//! and a small audio mixer, so it stays at a few MB of RAM.

#![windows_subsystem = "windows"]

mod audio;
mod keys;
mod synth;
mod sys;
mod ui;

use audio::{Config, Output, Player};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use synth::{Profile, FAMILIES, PROFILES};
use sys::{wide, CallMode, Settings};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const WM_HOTKEY_TOGGLE: u32 = WM_APP + 2;
const TIMER_ID: usize = 1;

// Menu command ids
pub(crate) const CMD_ENABLED: usize = 1;
pub(crate) const CMD_DEMO: usize = 2;
pub(crate) const CMD_PROFILE: usize = 100; // + profile index
pub(crate) const CMD_VOLUME: usize = 200; // + 1..=10
pub(crate) const CMD_TONE: usize = 300; // + 0..=4
pub(crate) const CMD_SPATIAL: usize = 401;
pub(crate) const CMD_RELEASE: usize = 402;
pub(crate) const CMD_MOUSE: usize = 403;
pub(crate) const CMD_LOGIN: usize = 404;
pub(crate) const CMD_CALL: usize = 500; // + call mode index
pub(crate) const CMD_QUIT: usize = 999;
pub(crate) const CMD_OPEN: usize = 3;

pub(crate) const TONES: [(f64, &str); 5] = [(-1.0, "Warm"), (-0.5, "Warmer"), (0.0, "Neutral"), (0.5, "Brighter"), (1.0, "Bright")];

pub(crate) struct App {
    hwnd: HWND,
    settings: Settings,
    player: Arc<Player>,
    output: Option<Output>,
    held: HashSet<u32>,
    key_times: VecDeque<Instant>,
    wpm: usize,
    on_call: bool,
    ticks: u64,
    icon_on: HICON,
    icon_off: HICON,
    light: bool,
    taskbar_created: u32,
    last_trim: Instant,
    // The window
    ui: HWND,
    ui_hits: Vec<(RECT, ui::Hit)>,
    hover_pt: Option<(i32, i32)>,
    pressed: Option<usize>,
    drag: Option<ui::Hit>,
    dark: bool,
    fonts: Option<ui::Fonts>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub(crate) fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

impl App {
    fn profile_index(&self) -> usize {
        Profile::index_of(&self.settings.profile)
    }

    fn push(&self) {
        let s = &self.settings;
        self.player.set_config(Config {
            enabled: s.enabled,
            volume: s.volume as f32,
            spatial: s.spatial,
            key_release: s.key_release,
            mouse: s.mouse,
            duck: if self.on_call { s.call_mode.factor() } else { 1.0 },
        });
    }

    fn reload(&self, demo: bool) {
        self.player.load(self.profile_index(), self.settings.tone, demo);
    }

    fn open_audio(&mut self) {
        self.output = None;
        match self.player.open() {
            Ok((out, rate_changed)) => {
                self.output = Some(out);
                if rate_changed {
                    self.reload(false);
                }
            }
            Err(_) => self.output = None,
        }
    }

    fn on_key(&mut self, vk: u32, down: bool) {
        if down {
            if !self.held.insert(vk) {
                return; // auto-repeat
            }
            let ctrl = self.held.contains(&0xA2) || self.held.contains(&0xA3);
            let alt = self.held.contains(&0xA4) || self.held.contains(&0xA5);
            let shift = self.held.contains(&0xA0) || self.held.contains(&0xA1);
            if vk == 0x4B && ctrl && alt && shift {
                unsafe { PostMessageW(self.hwnd, WM_HOTKEY_TOGGLE, 0, 0) };
                return;
            }
            self.player.play_key(vk, true, false);
            self.key_times.push_back(Instant::now());
            self.settings.count += 1;
        } else {
            self.held.remove(&vk);
            self.player.play_key(vk, false, false);
        }
    }

    fn status_line(&self) -> String {
        let mut s = format!("{} wpm · {} keys today", self.wpm, group(self.settings.count));
        if self.on_call && self.settings.call_mode != CallMode::Keep {
            s += if self.settings.call_mode == CallMode::Mute { " · muted for call" } else { " · softer for call" };
        }
        s
    }

    fn tick(&mut self) {
        self.ticks += 1;
        let now = Instant::now();
        while self.key_times.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(10)) {
            self.key_times.pop_front();
        }
        self.wpm = self.key_times.len() * 6 / 5; // chars in last 10 s -> words per minute

        let today = sys::today();
        if self.settings.count_date != today {
            self.settings.count_date = today;
            if self.ticks > 1 {
                self.settings.count = 0;
            }
            self.settings.save();
        }
        if self.ticks % 5 == 0 {
            self.settings.save();
        }

        if self.ticks % 2 == 0 {
            let call = sys::mic_in_use();
            if call != self.on_call {
                self.on_call = call;
                self.push();
            }
            // Output device unplugged or default device changed: reopen.
            let dead = self.output.as_ref().map_or(true, |o| o.dead.load(Ordering::Relaxed));
            let moved = self.output.as_ref().is_some_and(|o| Some(&o.device_name) != audio::default_device_name().as_ref());
            if dead || moved {
                self.open_audio();
            }
            if sys::light_apps() == self.dark {
                self.apply_theme();
                self.refresh_ui();
            }
            let light = sys::light_taskbar();
            if light != self.light {
                self.light = light;
                self.rebuild_icons();
            }
        }
        if self.last_trim.elapsed() > Duration::from_secs(60) {
            self.last_trim = now;
            sys::trim_memory();
        }
        self.update_tray(NIM_MODIFY);
        self.refresh_ui();
    }

    fn rebuild_icons(&mut self) {
        unsafe {
            DestroyIcon(self.icon_on);
            DestroyIcon(self.icon_off);
        }
        self.icon_on = make_icon(true, self.light);
        self.icon_off = make_icon(false, self.light);
    }

    fn update_tray(&self, op: u32) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY;
            nid.hIcon = if self.settings.enabled { self.icon_on } else { self.icon_off };
            let name = &PROFILES[self.profile_index()].name;
            let tip = format!("Thock · {} · {}\n{}", name, if self.settings.enabled { "on" } else { "off" }, self.status_line());
            for (i, c) in tip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
                nid.szTip[i] = c;
            }
            Shell_NotifyIconW(op, &nid);
        }
    }

    fn build_menu(&self) -> HMENU {
        unsafe {
            let s = &self.settings;
            let menu = CreatePopupMenu();
            let add = |m: HMENU, flags: u32, id: usize, text: &str| {
                let w = wide(text);
                AppendMenuW(m, flags, id, w.as_ptr());
            };
            let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
            let radio = |on: bool| MFT_RADIOCHECK | if on { MF_CHECKED } else { MF_UNCHECKED };

            add(menu, MF_STRING | MF_GRAYED, 0, &format!("Thock · {}", self.status_line()));
            add(menu, MF_STRING | MF_DEFAULT, CMD_OPEN, "Open Thock");
            add(menu, MF_SEPARATOR, 0, "");
            add(menu, MF_STRING | check(s.enabled), CMD_ENABLED, "Sound on\tCtrl+Alt+Shift+K");
            add(menu, MF_SEPARATOR, 0, "");

            // Switches, grouped by family.
            let cur = self.profile_index();
            for fam in FAMILIES {
                add(menu, MF_STRING | MF_GRAYED, 0, &fam.to_uppercase());
                for (i, p) in PROFILES.iter().enumerate().filter(|(_, p)| p.family == fam) {
                    add(menu, MF_STRING | radio(i == cur), CMD_PROFILE + i, &format!("    {}  —  {}", p.name, p.blurb));
                }
            }
            add(menu, MF_STRING, CMD_DEMO, "Play sample");
            add(menu, MF_SEPARATOR, 0, "");

            let vol = CreatePopupMenu();
            let cur_vol = (s.volume * 10.0).round() as usize;
            for v in (1..=10).rev() {
                add(vol, MF_STRING | radio(v == cur_vol), CMD_VOLUME + v, &format!("{}%", v * 10));
            }
            add(menu, MF_POPUP, vol as usize, &format!("Volume  ({}%)", cur_vol * 10));

            let tone = CreatePopupMenu();
            let cur_tone = (0..TONES.len()).min_by(|&a, &b| (TONES[a].0 - s.tone).abs().total_cmp(&(TONES[b].0 - s.tone).abs())).unwrap_or(2);
            for (i, t) in TONES.iter().enumerate() {
                add(tone, MF_STRING | radio(i == cur_tone), CMD_TONE + i, t.1);
            }
            add(menu, MF_POPUP, tone as usize, &format!("Tone  ({})", TONES[cur_tone].1));

            let call = CreatePopupMenu();
            for (i, m) in CallMode::ALL.iter().enumerate() {
                add(call, MF_STRING | radio(*m == s.call_mode), CMD_CALL + i, m.name());
            }
            add(menu, MF_POPUP, call as usize, &format!("When the mic is in use  ({})", s.call_mode.name()));
            add(menu, MF_SEPARATOR, 0, "");

            add(menu, MF_STRING | check(s.spatial), CMD_SPATIAL, "Spatial audio");
            add(menu, MF_STRING | check(s.key_release), CMD_RELEASE, "Key release sound");
            add(menu, MF_STRING | check(s.mouse), CMD_MOUSE, "Mouse clicks");
            add(menu, MF_STRING | check(sys::launch_at_login()), CMD_LOGIN, "Launch at login");
            add(menu, MF_SEPARATOR, 0, "");
            let mem = format!(
                "Memory: {:.1} MB  (sounds {:.1} MB)",
                sys::private_bytes() as f64 / 1048576.0,
                self.player.bank_bytes() as f64 / 1048576.0
            );
            add(menu, MF_STRING | MF_GRAYED, 0, &mem);
            add(menu, MF_STRING, CMD_QUIT, "Quit");
            menu
        }
    }

    fn command(&mut self, cmd: usize) {
        self.command_inner(cmd);
        self.refresh_ui();
    }

    fn command_inner(&mut self, cmd: usize) {
        let s = &mut self.settings;
        match cmd {
            CMD_ENABLED => s.enabled = !s.enabled,
            CMD_DEMO => {
                self.player.demo_async();
                return;
            }
            CMD_OPEN => {
                self.show_ui();
                return;
            }
            CMD_SPATIAL => s.spatial = !s.spatial,
            CMD_RELEASE => s.key_release = !s.key_release,
            CMD_MOUSE => s.mouse = !s.mouse,
            CMD_LOGIN => sys::set_launch_at_login(!sys::launch_at_login()),
            CMD_QUIT => unsafe {
                // Posted, so WM_DESTROY runs after this borrow of the app ends.
                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                return;
            },
            c if (CMD_PROFILE..CMD_PROFILE + PROFILES.len()).contains(&c) => {
                s.profile = PROFILES[c - CMD_PROFILE].id.to_string();
                s.save();
                self.reload(true);
                self.update_tray(NIM_MODIFY);
                return;
            }
            c if (CMD_VOLUME + 1..=CMD_VOLUME + 10).contains(&c) => {
                s.volume = (c - CMD_VOLUME) as f64 / 10.0;
                self.push();
                self.player.demo_async();
                s_save(&self.settings);
                return;
            }
            c if (CMD_TONE..CMD_TONE + TONES.len()).contains(&c) => {
                s.tone = TONES[c - CMD_TONE].0;
                s.save();
                self.reload(true);
                return;
            }
            c if (CMD_CALL..CMD_CALL + 3).contains(&c) => s.call_mode = CallMode::ALL[c - CMD_CALL],
            _ => return,
        }
        self.settings.save();
        self.push();
        self.update_tray(NIM_MODIFY);
    }
}

fn s_save(s: &Settings) {
    s.save();
}

fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ---------------------------------------------------------------- tray icon

/// Draws a small keyboard: filled when sound is on, outline when off.
fn make_icon(on: bool, light_taskbar: bool) -> HICON {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let body = |gx: i32, gy: i32| {
            (1..=14).contains(&gx) && (4..=11).contains(&gy) && !((gx == 1 || gx == 14) && (gy == 4 || gy == 11))
        };
        let hole = |gx: i32, gy: i32| {
            (gy == 6 && (3..=12).contains(&gx) && gx % 2 == 1) || (gy == 9 && (4..=11).contains(&gx))
        };
        let (r, g, b) = if light_taskbar { (0x20, 0x20, 0x20) } else { (0xF2, 0xF2, 0xF2) };

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let color = CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        for y in 0..size {
            for x in 0..size {
                let (gx, gy) = (x * 16 / size, y * 16 / size);
                let inside = body(gx, gy);
                let lit = if on {
                    inside && !hole(gx, gy)
                } else {
                    inside && !(body(gx - 1, gy) && body(gx + 1, gy) && body(gx, gy - 1) && body(gx, gy + 1))
                        || (inside && hole(gx, gy) && gy == 9)
                };
                px[(y * size + x) as usize] = if lit { 0xFF00_0000 | (r << 16) | (g << 8) | b } else { 0 };
            }
        }
        let mask = CreateBitmap(size, size, 1, 1, null());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

// ---------------------------------------------------------------- hooks & window

unsafe extern "system" fn keyboard_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(l as *const KBDLLHOOKSTRUCT);
        let msg = w as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        if down || up {
            with_app(|a| a.on_key(k.vkCode, down));
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let msg = w as u32;
        let down = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN);
        let up = matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP);
        if down || up {
            let m = &*(l as *const MSLLHOOKSTRUCT);
            let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let width = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
            let x = ((m.pt.x - left) as f64 / width as f64).clamp(0.0, 1.0);
            with_app(|a| a.player.play_mouse(down, x));
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            let ev = (l & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                with_app(|a| a.show_ui());
            } else if ev == WM_RBUTTONUP {
                // Build the menu, then release the app borrow: hooks keep firing while it is open.
                if let Some(menu) = with_app(|a| a.build_menu()) {
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, null());
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                    DestroyMenu(menu);
                    if cmd > 0 {
                        with_app(|a| a.command(cmd as usize));
                    }
                }
            }
            0
        }
        ui::WM_SHOW_UI => {
            with_app(|a| a.show_ui());
            0
        }
        WM_HOTKEY_TOGGLE => {
            with_app(|a| a.command(CMD_ENABLED));
            0
        }
        WM_TIMER => {
            with_app(|a| a.tick());
            0
        }
        WM_DESTROY => {
            with_app(|a| {
                a.settings.save();
                let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = a.hwnd;
                nid.uID = 1;
                Shell_NotifyIconW(NIM_DELETE, &nid);
            });
            PostQuitMessage(0);
            0
        }
        _ => {
            // Explorer restarted: put the tray icon back.
            if with_app(|a| msg == a.taskbar_created && a.taskbar_created != 0) == Some(true) {
                with_app(|a| a.update_tray(NIM_ADD));
                return 0;
            }
            DefWindowProcW(hwnd, msg, w, l)
        }
    }
}

fn main() {
    unsafe {
        // One copy at a time.
        let mutex_name = wide("Local\\ThockForWindows.SingleInstance");
        let _mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
        let tray_only = std::env::args().any(|a| a == "--tray");
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Already running: bring its window up instead of starting a second copy.
            let class = wide("ThockTrayWindow");
            let existing = FindWindowW(class.as_ptr(), null());
            if !existing.is_null() && !tray_only {
                AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(existing, ui::WM_SHOW_UI, 0, 0);
            }
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinst = GetModuleHandleW(null());
        let class = wide("ThockTrayWindow");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);
        let title = wide("Thock");
        let hwnd = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), hinst, null());

        let app_icon = LoadIconW(hinst, 1 as _);
        ui::register(hinst, app_icon);
        let ui_hwnd = ui::create(hinst);

        let mut settings = Settings::load();
        if settings.count_date != sys::today() {
            settings.count = 0;
        }
        let light = sys::light_taskbar();
        let player = Player::new(Config { enabled: true, volume: 0.6, spatial: true, key_release: true, mouse: false, duck: 1.0 });
        let mut app = App {
            hwnd,
            settings,
            player,
            output: None,
            held: HashSet::new(),
            key_times: VecDeque::new(),
            wpm: 0,
            on_call: false,
            ticks: 0,
            icon_on: make_icon(true, light),
            icon_off: make_icon(false, light),
            light,
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            last_trim: Instant::now(),
            ui: ui_hwnd,
            ui_hits: Vec::new(),
            hover_pt: None,
            pressed: None,
            drag: None,
            dark: true,
            fonts: None,
        };
        app.push();
        app.open_audio();
        app.reload(false);
        app.update_tray(NIM_ADD);
        APP.with(|a| *a.borrow_mut() = Some(app));
        if !tray_only {
            with_app(|a| a.show_ui());
        }

        let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hinst, 0);
        let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
        SetTimer(hwnd, TIMER_ID, 1000, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnhookWindowsHookEx(kb);
        UnhookWindowsHookEx(ms);
        APP.with(|a| *a.borrow_mut() = None);
    }
}
