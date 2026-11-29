//! The Tock window: a compact two-column panel. Switches on the left, controls on the right.
//! Drawn into a back buffer with GDI+ (anti-aliased shapes) and GDI (ClearType text):
//! no UI framework, so it costs almost no RAM. Closing it hides it; Tock keeps running in the tray.
//!
//! Design: quiet graphite chrome, one bright moment. The selected switch is drawn as a real
//! PBT keycap (cream top face, side wall, soft shadow, copper stem dot). Keycaps are the
//! signature and appear only there and in the shortcut hint. Spacing sits on a 4px grid.

use crate::gfx::Canvas;
use crate::synth::{FAMILIES, PROFILES};
use crate::sys::{self, wide, CallMode};
use crate::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[repr(C)]
struct Margins {
    l: i32,
    r: i32,
    t: i32,
    b: i32,
}
windows_targets::link!("dwmapi.dll" "system" fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const Margins) -> i32);

pub const WM_SHOW_UI: u32 = WM_APP + 3;
const WM_FIT_UI: u32 = WM_APP + 4;
const WM_MOUSELEAVE: u32 = 0x02A3;
pub const UI_CLASS: &str = "TockWindow";
const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

// Layout in device-independent pixels, all on a 4px grid.
const PAD: f32 = 24.0;
const LEFT_W: f32 = 352.0; // three 112px switches with 8px gaps
const GUTTER: f32 = 24.0;
const RIGHT_W: f32 = 232.0;
const WIDTH: f32 = PAD + LEFT_W + GUTTER + RIGHT_W + PAD;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Cmd(usize),
    Volume,
    Tone,
}

#[derive(Clone, Copy)]
enum F {
    Title,
    Status,
    Label,
    Name,
    Small,
    Body,
    Strong,
}

#[derive(Clone, Copy)]
enum C {
    Text,
    Sub,
    Muted,
}

enum Elem {
    Icon { r: RECT },
    Text { r: RECT, text: String, font: F, color: C, flags: u32 },
    Panel { r: RECT },
    Toggle { r: RECT, hr: RECT, on: bool, hit: Hit },
    SwitchBtn { r: RECT, name: &'static str, blurb: &'static str, selected: bool, hit: Hit },
    Slider { r: RECT, value: f32, hit: Hit },
    SegBg { r: RECT },
    SegPart { r: RECT, label: &'static str, selected: bool, hit: Hit },
    Button { r: RECT, label: &'static str, primary: bool, hit: Hit },
    Keys { x: i32, y: i32, keys: &'static [&'static str] },
    Line { r: RECT },
}

impl Elem {
    fn hit(&self) -> Option<(RECT, Hit)> {
        match self {
            Elem::Toggle { hr, hit, .. } => Some((*hr, *hit)),
            Elem::SwitchBtn { r, hit, .. } | Elem::Slider { r, hit, .. } | Elem::SegPart { r, hit, .. } | Elem::Button { r, hit, .. } => {
                Some((*r, *hit))
            }
            _ => None,
        }
    }
}

/// Fonts and the header icon, made for one DPI.
pub struct Fonts {
    dpi: u32,
    f: [HFONT; 7],
    icon: HICON,
}

impl Fonts {
    fn new(dpi: u32) -> Self {
        let s = dpi as f32 / 96.0;
        let face = wide("Segoe UI");
        let mk = |size: f32, weight: i32| unsafe {
            CreateFontW(-(size * s).round() as i32, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32,
                DEFAULT_PITCH as u32, face.as_ptr())
        };
        let isz = (32.0 * s).round() as i32;
        let icon = unsafe { LoadImageW(GetModuleHandleW(null()), 1 as _, IMAGE_ICON, isz, isz, 0) } as HICON;
        // Title, status, group label, switch name, small, body, strong. Weights 400 and 600 only.
        Fonts { dpi, f: [mk(18.0, 600), mk(12.0, 400), mk(12.0, 400), mk(13.0, 400), mk(11.0, 400), mk(13.0, 400), mk(13.0, 600)], icon }
    }
    fn get(&self, f: F) -> HFONT {
        self.f[f as usize]
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for f in self.f {
                DeleteObject(f);
            }
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
    }
}

/// Graphite ramp, three text roles, one copper accent used only on the selected keycap.
struct Pal {
    bg: u32,
    panel: u32,
    card: u32,
    hover: u32,
    raised: u32,
    border: u32,
    text: u32,
    sub: u32,
    muted: u32,
    on: u32,      // "on" controls: the primary text tone, not the accent
    on_knob: u32,
    off: u32,
    knob: u32,
    track: u32,
    line: u32,
    shadow: u32,
}

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

fn blend(a: u32, b: u32, t: f32) -> u32 {
    let ch = |c: u32, sh: u32| ((c >> sh) & 0xFF) as f32;
    let mix = |sh: u32| (ch(a, sh) * t + ch(b, sh) * (1.0 - t)).round() as u32;
    mix(0) | (mix(8) << 8) | (mix(16) << 16)
}

// The keycap moment: warm PBT plastic and a copper stem. Same in both themes.
const CAP_TOP: u32 = rgb(246, 242, 232);
const CAP_SIDE: u32 = rgb(205, 196, 178);
const CAP_INK: u32 = rgb(44, 38, 31);
const CAP_SUB: u32 = rgb(122, 111, 96);
const COPPER: u32 = rgb(224, 112, 40);

fn pal(dark: bool) -> Pal {
    if dark {
        Pal { bg: rgb(22, 23, 26), panel: rgb(29, 30, 34), card: rgb(34, 35, 40), hover: rgb(42, 44, 50), raised: rgb(52, 54, 61),
              border: rgb(48, 50, 56), text: rgb(236, 236, 238), sub: rgb(166, 168, 175), muted: rgb(134, 136, 144),
              on: rgb(236, 236, 238), on_knob: rgb(22, 23, 26), off: rgb(64, 66, 74), knob: rgb(236, 236, 238),
              track: rgb(56, 58, 65), line: rgb(43, 45, 51), shadow: rgb(10, 10, 12) }
    } else {
        Pal { bg: rgb(243, 243, 241), panel: rgb(250, 250, 249), card: rgb(255, 255, 255), hover: rgb(238, 238, 235), raised: rgb(255, 255, 255),
              border: rgb(222, 222, 218), text: rgb(28, 28, 30), sub: rgb(88, 88, 94), muted: rgb(118, 118, 124),
              on: rgb(28, 28, 30), on_knob: rgb(255, 255, 255), off: rgb(204, 204, 200), knob: rgb(255, 255, 255),
              track: rgb(220, 220, 216), line: rgb(230, 230, 226), shadow: rgb(190, 186, 178) }
    }
}

fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn same(a: &RECT, b: &RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}

fn tone_name(t: f64) -> &'static str {
    match t {
        t if t < -0.6 => "Warm",
        t if t < -0.2 => "Warmer",
        t if t <= 0.2 => "Neutral",
        t if t <= 0.6 => "Brighter",
        _ => "Bright",
    }
}

fn sentence(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c.flat_map(|ch| ch.to_lowercase())).collect(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------- window plumbing

pub unsafe fn register(hinst: HINSTANCE, icon: HICON) {
    let class = wide(UI_CLASS);
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(ui_wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: icon,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class.as_ptr(),
    };
    RegisterClassW(&wc);
}

pub unsafe fn create(hinst: HINSTANCE) -> HWND {
    let (class, title) = (wide(UI_CLASS), wide("Tock"));
    CreateWindowExW(0, class.as_ptr(), title.as_ptr(), STYLE, CW_USEDEFAULT, CW_USEDEFAULT, 680, 520,
        null_mut(), null_mut(), hinst, null())
}

unsafe extern "system" fn ui_wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let x = (l & 0xFFFF) as i16 as i32;
    let y = ((l >> 16) & 0xFFFF) as i16 as i32;
    let handled = match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let ok = with_app(|a| a.paint_ui(hdc)).is_some();
            EndPaint(hwnd, &ps);
            if !ok {
                InvalidateRect(hwnd, null(), 0);
            }
            Some(0)
        }
        WM_ERASEBKGND => Some(1),
        WM_SETCURSOR if (l & 0xFFFF) as u32 == HTCLIENT => {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            ScreenToClient(hwnd, &mut pt);
            let over = with_app(|a| a.ui_hits.iter().any(|(r, _)| inside(r, pt.x, pt.y))).unwrap_or(false);
            SetCursor(LoadCursorW(null_mut(), if over { IDC_HAND } else { IDC_ARROW }));
            Some(1)
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSELEAVE => with_app(|a| {
            a.ui_mouse(msg, x, y);
            0
        }),
        WM_FIT_UI => with_app(|a| {
            a.fit_ui();
            0
        }),
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            PostMessageW(hwnd, WM_FIT_UI, 0, 0);
            Some(0)
        }
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE); // keep running in the tray
            sys::trim_memory();
            Some(0)
        }
        _ => None,
    };
    handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
}

// ---------------------------------------------------------------- app side

impl App {
    pub fn show_ui(&mut self) {
        unsafe {
            self.apply_theme();
            self.fit_ui();
            ShowWindow(self.ui, if IsIconic(self.ui) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(self.ui);
        }
    }

    pub fn refresh_ui(&self) {
        unsafe {
            if IsWindowVisible(self.ui) != 0 {
                InvalidateRect(self.ui, null(), 0);
            }
        }
    }

    /// Follows the Windows app theme (dark title bar too; ignored on older Windows 10).
    pub fn apply_theme(&mut self) {
        self.dark = !sys::light_apps();
        let on: BOOL = self.dark as BOOL;
        unsafe {
            if DwmSetWindowAttribute(self.ui, 20, &on as *const BOOL as _, 4) != 0 {
                DwmSetWindowAttribute(self.ui, 19, &on as *const BOOL as _, 4); // Windows 10 1809-1909
            }
            // Translucent acrylic backdrop (Windows 11 22H2+). Older Windows refuses it and stays opaque.
            let acrylic: i32 = 3; // DWMSBT_TRANSIENTWINDOW
            self.glass = DwmSetWindowAttribute(self.ui, 38, &acrylic as *const i32 as _, 4) == 0;
            if self.glass {
                let m = Margins { l: -1, r: -1, t: -1, b: -1 };
                DwmExtendFrameIntoClientArea(self.ui, &m);
            }
        }
    }

    fn scale(&self) -> f32 {
        sys::dpi_for_window(self.ui).max(96) as f32 / 96.0
    }

    pub fn fit_ui(&mut self) {
        unsafe {
            let dpi = sys::dpi_for_window(self.ui).max(96);
            let s = dpi as f32 / 96.0;
            let (_, h) = self.layout(s);
            let mut r = rect(0, 0, (WIDTH * s).round() as i32, h);
            sys::adjust_window_rect(&mut r, STYLE, dpi);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let mut cur: RECT = std::mem::zeroed();
            GetWindowRect(self.ui, &mut cur);
            if cur.right - cur.left != w || cur.bottom - cur.top != h {
                SetWindowPos(self.ui, null_mut(), 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }

    fn layout(&self, s: f32) -> (Vec<Elem>, i32) {
        let px = |v: f32| (v * s).round() as i32;
        let st = &self.settings;
        let single = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
        let mut e = Vec::with_capacity(72);
        let (pad, w) = (px(PAD), px(WIDTH));
        let lx = pad;
        let lw = px(LEFT_W);
        let rx = lx + lw + px(GUTTER);
        let rw = w - pad - rx;
        let mut y = px(20.0);

        // Header: icon, name, live figures, master switch.
        e.push(Elem::Icon { r: rect(lx, y + px(4.0), lx + px(32.0), y + px(36.0)) });
        let tx = lx + px(44.0);
        e.push(Elem::Text { r: rect(tx, y, rx, y + px(24.0)), text: "Tock".into(), font: F::Title, color: C::Text, flags: single });
        e.push(Elem::Text { r: rect(tx, y + px(24.0), rx + px(64.0), y + px(40.0)), text: self.status_line(), font: F::Status, color: C::Sub, flags: single });
        let tr = rect(w - pad - px(44.0), y + px(8.0), w - pad, y + px(32.0));
        let label_r = rect(w - pad - px(152.0), y, w - pad - px(56.0), y + px(40.0));
        e.push(Elem::Text { r: label_r, text: if st.enabled { "Sound on".into() } else { "Sound off".into() }, font: F::Body, color: C::Sub, flags: single | DT_RIGHT });
        e.push(Elem::Toggle { r: tr, hr: rect(label_r.left, y, w - pad, y + px(40.0)), on: st.enabled, hit: Hit::Cmd(CMD_ENABLED) });
        y += px(64.0);
        let top = y;

        // Left column: switch grid by family. Label sits 8 above its row, groups 16 apart.
        let gap = px(8.0);
        let colw = (lw - 2 * gap) / 3;
        let bh = px(48.0);
        let cur = self.profile_index();
        let mut ly = top;
        for fam in FAMILIES {
            e.push(Elem::Text { r: rect(lx, ly, lx + lw, ly + px(16.0)), text: sentence(fam), font: F::Label, color: C::Sub, flags: single });
            ly += px(24.0);
            for (k, (i, p)) in PROFILES.iter().enumerate().filter(|(_, p)| p.family == fam).enumerate() {
                let x = lx + (k as i32 % 3) * (colw + gap);
                e.push(Elem::SwitchBtn { r: rect(x, ly, x + colw, ly + bh), name: p.name, blurb: p.blurb, selected: i == cur, hit: Hit::Cmd(CMD_PROFILE + i) });
            }
            ly += bh + px(16.0);
        }
        let bottom = ly - px(16.0);

        // Right column: one panel of controls, as tall as the grid.
        e.push(Elem::Panel { r: rect(rx, top, rx + rw, bottom) });
        let ip = px(16.0);
        let (cx0, cx1) = (rx + ip, rx + rw - ip);
        let mut cy = top + px(16.0);
        let row = |e: &mut Vec<Elem>, cy: i32, left: &str, right: String| {
            e.push(Elem::Text { r: rect(cx0, cy, cx1, cy + px(20.0)), text: left.into(), font: F::Body, color: C::Text, flags: single });
            e.push(Elem::Text { r: rect(cx0, cy, cx1, cy + px(20.0)), text: right, font: F::Body, color: C::Sub, flags: single | DT_RIGHT });
        };
        row(&mut e, cy, "Volume", format!("{}%", (st.volume * 100.0).round()));
        cy += px(24.0);
        e.push(Elem::Slider { r: rect(cx0, cy, cx1, cy + px(20.0)), value: st.volume as f32, hit: Hit::Volume });
        cy += px(36.0);
        row(&mut e, cy, "Tone", tone_name(st.tone).into());
        cy += px(24.0);
        e.push(Elem::Slider { r: rect(cx0, cy, cx1, cy + px(20.0)), value: ((st.tone + 1.0) / 2.0) as f32, hit: Hit::Tone });
        cy += px(36.0);
        e.push(Elem::Line { r: rect(cx0, cy, cx1, cy + px(1.0).max(1)) });
        cy += px(12.0);

        let login = sys::launch_at_login();
        for (label, on, cmd) in [
            ("Spatial audio", st.spatial, CMD_SPATIAL),
            ("Key release sound", st.key_release, CMD_RELEASE),
            ("Mouse clicks", st.mouse, CMD_MOUSE),
            ("Launch at login", login, CMD_LOGIN),
        ] {
            let rh = px(36.0);
            e.push(Elem::Text { r: rect(cx0, cy, cx1 - px(48.0), cy + rh), text: label.into(), font: F::Body, color: C::Text, flags: single });
            let t = rect(cx1 - px(36.0), cy + px(8.0), cx1, cy + px(28.0));
            e.push(Elem::Toggle { r: t, hr: rect(rx, cy, rx + rw, cy + rh), on, hit: Hit::Cmd(cmd) });
            cy += rh;
        }
        cy += px(12.0);
        e.push(Elem::Line { r: rect(cx0, cy, cx1, cy + px(1.0).max(1)) });
        cy += px(16.0);
        e.push(Elem::Text { r: rect(cx0, cy, cx1, cy + px(20.0)), text: "When the mic is in use".into(), font: F::Body, color: C::Text, flags: single });
        cy += px(28.0);
        let seg = rect(cx0, cy, cx1, cy + px(32.0));
        e.push(Elem::SegBg { r: seg });
        let sw = (seg.right - seg.left) / 3;
        for (i, m) in CallMode::ALL.iter().enumerate() {
            let l = seg.left + sw * i as i32;
            let r = if i == 2 { seg.right } else { l + sw };
            e.push(Elem::SegPart { r: rect(l, seg.top, r, seg.bottom), label: m.name(), selected: *m == st.call_mode, hit: Hit::Cmd(CMD_CALL + i) });
        }
        let panel_bottom = bottom.max(cy + px(32.0) + px(16.0));
        if let Some(Elem::Panel { r }) = e.iter_mut().find(|el| matches!(el, Elem::Panel { .. })) {
            r.bottom = panel_bottom;
        }

        // Footer: the shortcut as keycaps on the left, actions on the right.
        let fy = panel_bottom + px(16.0);
        let bh = px(36.0);
        static KEYS: [&str; 4] = ["Ctrl", "Alt", "Shift", "K"];
        e.push(Elem::Keys { x: lx, y: fy + (bh - px(24.0)) / 2, keys: &KEYS });
        e.push(Elem::Text { r: rect(lx + px(148.0), fy, rx - px(8.0), fy + bh), text: "turns sound on or off".into(), font: F::Small, color: C::Muted, flags: single });
        let qw = px(80.0);
        e.push(Elem::Button { r: rect(w - pad - qw, fy, w - pad, fy + bh), label: "Quit", primary: false, hit: Hit::Cmd(CMD_QUIT) });
        e.push(Elem::Button { r: rect(rx, fy, w - pad - qw - px(8.0), fy + bh), label: "Play sample", primary: true, hit: Hit::Cmd(CMD_DEMO) });
        (e, fy + bh + px(20.0))
    }

    pub fn paint_ui(&mut self, hdc_win: HDC) {
        unsafe {
            let dpi = sys::dpi_for_window(self.ui).max(96);
            if self.fonts.as_ref().map_or(true, |f| f.dpi != dpi) {
                self.fonts = Some(Fonts::new(dpi));
            }
            let s = dpi as f32 / 96.0;
            let pf = |v: f32| v * s;
            let pi = |v: f32| (v * s).round() as i32;
            let p = pal(self.dark);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.ui, &mut rc);
            let (cw, ch) = (rc.right.max(1), rc.bottom.max(1));

            let dc = CreateCompatibleDC(hdc_win);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = cw;
            bmi.bmiHeader.biHeight = -ch;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old_bmp = SelectObject(dc, bmp);
            // See-through surfaces when the acrylic backdrop is on.
            let sa: u8 = if self.glass { 170 } else { 255 };
            let sa2: u8 = if self.glass { 210 } else { 255 };
            let bg_a: u8 = if self.glass { if self.dark { 150 } else { 170 } } else { 255 };
            let mut icon_at: Option<RECT> = None;

            let (elems, height) = self.layout(s);
            let fonts = self.fonts.as_ref().unwrap();
            let hov = self.hover_pt;
            let dragging = self.drag.is_some();
            let is_hover = |r: &RECT| !dragging && hov.is_some_and(|(x, y)| inside(r, x, y));
            let pressed_r = self.pressed.and_then(|i| self.ui_hits.get(i)).map(|(r, _)| *r);
            let is_pressed = |r: &RECT| pressed_r.is_some_and(|pr| same(&pr, r)) && is_hover(r);
            let one = pf(1.0).max(1.0);

            {
                let cv = Canvas::from_bits(bits as *mut u8, cw, ch);
                cv.clear(p.bg, bg_a);
                let wh = |r: &RECT| (r.left, r.top, r.right - r.left, r.bottom - r.top);
                for el in &elems {
                    match el {
                        Elem::Icon { r } => icon_at = Some(*r),
                        Elem::Text { r, text, font, color, flags } => {
                            let c = match color { C::Text => p.text, C::Sub => p.sub, C::Muted => p.muted };
                            cv.text(dc, text, *r, fonts.get(*font), c, *flags);
                        }
                        Elem::Line { r } => {
                            let (x, y, w, h) = wh(r);
                            cv.round(x, y, w, h, 0.0, p.line);
                        }
                        Elem::Panel { r } => {
                            let (x, y, w, h) = wh(r);
                            cv.round_a(x, y, w, h, pf(16.0), p.panel, sa);
                            cv.outline(x, y, w, h, pf(16.0), p.border, one);
                        }
                        Elem::Toggle { r, hr, on, .. } => {
                            let (x, y, w, h) = wh(r);
                            let mut track = if *on { p.on } else { p.off };
                            if is_hover(hr) {
                                track = blend(track, p.bg, 0.85);
                            }
                            cv.round(x, y, w, h, h as f32 / 2.0, track);
                            let rad = h as f32 / 2.0 - pf(3.0);
                            let kx = if *on { (x + w) as f32 - h as f32 / 2.0 } else { x as f32 + h as f32 / 2.0 };
                            cv.circle(kx, y as f32 + h as f32 / 2.0, rad, if *on { p.on_knob } else { p.knob });
                        }
                        Elem::SwitchBtn { r, name, blurb, selected, .. } => {
                            let (x, y, w, h) = wh(r);
                            let center = DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
                            let m = pi(4.0);
                            if *selected {
                                // The moment: a cream PBT keycap with a side wall, a soft shadow and a copper stem.
                                let dip = if is_pressed(r) { pi(2.0) } else { 0 };
                                cv.round(x, y + pi(3.0), w, h - pi(2.0), pf(10.0), blend(p.shadow, p.bg, 0.55));
                                cv.round(x, y + dip, w, h - dip, pf(10.0), CAP_SIDE);
                                let (fx, fy, fw, fh) = (x + pi(4.0), y + pi(2.0) + dip, w - pi(8.0), h - pi(10.0));
                                cv.round(fx, fy, fw, fh, pf(8.0), CAP_TOP);
                                cv.circle((fx + fw) as f32 - pf(8.0), fy as f32 + pf(8.0), pf(2.5), COPPER);
                                cv.text(dc, name, rect(fx + m, fy + pi(3.0), fx + fw - m, fy + pi(21.0)), fonts.get(F::Strong), CAP_INK, center);
                                cv.text(dc, blurb, rect(fx + m, fy + pi(19.0), fx + fw - m, fy + fh - pi(2.0)), fonts.get(F::Small), CAP_SUB, center);
                            } else {
                                let hv = is_hover(r);
                                let dip = if is_pressed(r) { pi(1.0) } else { 0 };
                                cv.round_a(x, y + dip, w, h - dip, pf(10.0), if hv { p.hover } else { p.card }, sa);
                                cv.outline(x, y + dip, w, h - dip, pf(10.0), p.border, one);
                                cv.text(dc, name, rect(x + m, y + pi(6.0) + dip, x + w - m, y + pi(26.0) + dip), fonts.get(F::Name), p.text, center);
                                cv.text(dc, blurb, rect(x + m, y + pi(24.0) + dip, x + w - m, y + h - pi(6.0) + dip), fonts.get(F::Small), p.muted, center);
                            }
                        }
                        Elem::Slider { r, value, .. } => {
                            let kr = pf(7.0);
                            let cy = (r.top + r.bottom) as f32 / 2.0;
                            let (x0, x1) = (r.left as f32 + kr, r.right as f32 - kr);
                            let kx = x0 + (x1 - x0) * value.clamp(0.0, 1.0);
                            let th = pf(4.0).max(2.0);
                            let ty = (cy - th / 2.0).round() as i32;
                            cv.round(x0 as i32, ty, (x1 - x0) as i32, th as i32, th / 2.0, p.track);
                            cv.round(x0 as i32, ty, (kx - x0) as i32, th as i32, th / 2.0, p.sub);
                            let grow = if is_hover(r) || dragging { pf(1.0) } else { 0.0 };
                            cv.circle(kx, cy, kr + grow, p.on);
                        }
                        Elem::SegBg { r } => {
                            let (x, y, w, h) = wh(r);
                            cv.round_a(x, y, w, h, pf(10.0), p.card, sa);
                            cv.outline(x, y, w, h, pf(10.0), p.border, one);
                        }
                        Elem::SegPart { r, label, selected, .. } => {
                            let i = pi(4.0);
                            let (x, y, w, h) = (r.left + i, r.top + i, r.right - r.left - 2 * i, r.bottom - r.top - 2 * i);
                            if *selected {
                                cv.round_a(x, y, w, h, pf(6.0), p.raised, sa2);
                                cv.outline(x, y, w, h, pf(6.0), p.border, one);
                            } else if is_hover(r) {
                                cv.round_a(x, y, w, h, pf(6.0), p.hover, sa2);
                            }
                            cv.text(dc, label, *r, fonts.get(if *selected { F::Strong } else { F::Body }),
                                      if *selected { p.text } else { p.sub }, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
                        }
                        Elem::Button { r, label, primary, .. } => {
                            let (x, y, w, h) = wh(r);
                            let hv = is_hover(r);
                            let dip = if is_pressed(r) { pi(1.0) } else { 0 };
                            if *primary {
                                cv.round(x, y + dip, w, h - dip, pf(10.0), if hv { blend(p.on, p.bg, 0.88) } else { p.on });
                            } else {
                                cv.round_a(x, y + dip, w, h - dip, pf(10.0), if hv { p.hover } else { p.card }, sa);
                                cv.outline(x, y + dip, w, h - dip, pf(10.0), p.border, one);
                            }
                            cv.text(dc, label, rect(r.left, r.top + dip, r.right, r.bottom), fonts.get(F::Strong),
                                      if *primary { p.on_knob } else { p.text }, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
                        }
                        Elem::Keys { x, y, keys } => {
                            // Small keycaps: a raised face over a slightly deeper base.
                            let font = fonts.get(F::Small);
                            let of = SelectObject(dc, font);
                            let mut kx = *x;
                            let kh = pi(24.0);
                            for k in keys.iter() {
                                let wk: Vec<u16> = k.encode_utf16().collect();
                                let mut sz = SIZE { cx: 0, cy: 0 };
                                GetTextExtentPoint32W(dc, wk.as_ptr(), wk.len() as i32, &mut sz);
                                let kw = (sz.cx + pi(16.0)).max(kh);
                                cv.round(kx, *y, kw, kh, pf(6.0), p.border);
                                cv.round_a(kx + pi(1.0), *y + pi(1.0), kw - pi(2.0), kh - pi(4.0), pf(5.0), p.card, sa);
                                cv.text(dc, k, rect(kx, *y, kx + kw, *y + kh - pi(2.0)), font, p.sub,
                                          DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
                                kx += kw + pi(4.0);
                            }
                            SelectObject(dc, of);
                        }
                    }
                }
            }

            // The icon goes on last with GDI, which blends its alpha into the buffer.
            GdiFlush();
            if let (Some(r), false) = (icon_at, fonts.icon.is_null()) {
                DrawIconEx(dc, r.left, r.top, fonts.icon, r.right - r.left, r.bottom - r.top, 0, null_mut(), DI_NORMAL);
            }
            BitBlt(hdc_win, 0, 0, cw, ch, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(dc);

            self.ui_hits = elems.iter().filter_map(|e| e.hit()).collect();
            if height != ch {
                PostMessageW(self.ui, WM_FIT_UI, 0, 0);
            }
        }
    }

    pub fn ui_mouse(&mut self, msg: u32, x: i32, y: i32) {
        let idx = self.ui_hits.iter().position(|(r, _)| inside(r, x, y));
        unsafe {
            match msg {
                WM_MOUSEMOVE => {
                    if self.hover_pt.is_none() {
                        let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.ui, dwHoverTime: 0 };
                        TrackMouseEvent(&mut t);
                    }
                    let before = self.hover_pt.and_then(|(hx, hy)| self.ui_hits.iter().position(|(r, _)| inside(r, hx, hy)));
                    self.hover_pt = Some((x, y));
                    if let Some(d) = self.drag {
                        self.apply_drag(d, x);
                    } else if before != idx {
                        self.refresh_ui();
                    }
                }
                WM_MOUSELEAVE => {
                    self.hover_pt = None;
                    self.refresh_ui();
                }
                WM_LBUTTONDOWN => {
                    self.pressed = idx;
                    if let Some(i) = idx {
                        let h = self.ui_hits[i].1;
                        if matches!(h, Hit::Volume | Hit::Tone) {
                            self.drag = Some(h);
                            SetCapture(self.ui);
                            self.apply_drag(h, x);
                        }
                    }
                    self.refresh_ui();
                }
                WM_LBUTTONUP => {
                    if let Some(d) = self.drag.take() {
                        ReleaseCapture();
                        self.settings.save();
                        match d {
                            Hit::Volume => self.player.demo_async(),
                            _ => self.reload(true),
                        }
                    } else if idx.is_some() && idx == self.pressed {
                        if let Hit::Cmd(c) = self.ui_hits[idx.unwrap()].1 {
                            self.command(c);
                        }
                    }
                    self.pressed = None;
                    self.refresh_ui();
                }
                _ => {}
            }
        }
    }

    fn apply_drag(&mut self, h: Hit, x: i32) {
        let Some((r, _)) = self.ui_hits.iter().find(|(_, hit)| *hit == h).copied() else { return };
        let kr = (7.0 * self.scale()).round() as i32;
        let span = (r.right - r.left - 2 * kr).max(1);
        let v = ((x - r.left - kr) as f64 / span as f64).clamp(0.0, 1.0);
        match h {
            Hit::Volume => {
                self.settings.volume = (v * 100.0).round() / 100.0;
                self.push();
            }
            Hit::Tone => self.settings.tone = ((v * 2.0 - 1.0) * 20.0).round() / 20.0,
            Hit::Cmd(_) => {}
        }
        self.update_tray(windows_sys::Win32::UI::Shell::NIM_MODIFY);
        self.refresh_ui();
    }
}
