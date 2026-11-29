//! Settings file, registry helpers (mic in use, launch at login, light/dark taskbar) and dates.

use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---------------------------------------------------------------- settings

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CallMode {
    Keep,
    Softer,
    Mute,
}

impl CallMode {
    pub const ALL: [CallMode; 3] = [CallMode::Keep, CallMode::Softer, CallMode::Mute];
    pub fn name(self) -> &'static str {
        match self {
            CallMode::Keep => "Keep",
            CallMode::Softer => "Softer",
            CallMode::Mute => "Mute",
        }
    }
    pub fn factor(self) -> f32 {
        match self {
            CallMode::Keep => 1.0,
            CallMode::Softer => 0.35,
            CallMode::Mute => 0.0,
        }
    }
}

pub struct Settings {
    pub enabled: bool,
    pub profile: String,
    pub volume: f64,
    pub tone: f64,
    pub spatial: bool,
    pub key_release: bool,
    pub mouse: bool,
    pub call_mode: CallMode,
    pub count_date: String,
    pub count: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            profile: "thock".into(),
            volume: 0.6,
            tone: 0.0,
            spatial: true,
            key_release: true,
            mouse: false,
            call_mode: CallMode::Softer,
            count_date: String::new(),
            count: 0,
        }
    }
}

fn settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Tock").join("settings.txt")
}

impl Settings {
    pub fn load() -> Self {
        let mut s = Settings::default();
        let Ok(text) = std::fs::read_to_string(settings_path()) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let b = v == "true";
            match k {
                "enabled" => s.enabled = b,
                "profile" => s.profile = v.to_string(),
                "volume" => s.volume = v.parse().unwrap_or(s.volume).clamp(0.0, 1.0),
                "tone" => s.tone = v.parse().unwrap_or(s.tone).clamp(-1.0, 1.0),
                "spatial" => s.spatial = b,
                "key_release" => s.key_release = b,
                "mouse" => s.mouse = b,
                "call_mode" => {
                    s.call_mode = CallMode::ALL.into_iter().find(|m| m.name() == v).unwrap_or(s.call_mode)
                }
                "count_date" => s.count_date = v.to_string(),
                "count" => s.count = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) {
        let p = settings_path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = format!(
            "enabled={}\nprofile={}\nvolume={}\ntone={}\nspatial={}\nkey_release={}\nmouse={}\ncall_mode={}\ncount_date={}\ncount={}\n",
            self.enabled, self.profile, self.volume, self.tone, self.spatial, self.key_release,
            self.mouse, self.call_mode.name(), self.count_date, self.count
        );
        let _ = std::fs::write(p, text);
    }
}

pub fn today() -> String {
    unsafe {
        let mut t: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut t);
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
    }
}

// ---------------------------------------------------------------- registry

fn reg_qword(key: HKEY, sub: &[u16], value: &str) -> Option<u64> {
    let v = wide(value);
    let mut data: u64 = 0;
    let mut size = 8u32;
    let r = unsafe {
        RegGetValueW(key, sub.as_ptr(), v.as_ptr(), RRF_RT_REG_QWORD, null_mut(), &mut data as *mut u64 as _, &mut size)
    };
    (r == ERROR_SUCCESS).then_some(data)
}

fn reg_dword(key: HKEY, sub: &str, value: &str) -> Option<u32> {
    let (s, v) = (wide(sub), wide(value));
    let mut data: u32 = 0;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(key, s.as_ptr(), v.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut data as *mut u32 as _, &mut size)
    };
    (r == ERROR_SUCCESS).then_some(data)
}

/// True when any app's microphone access is currently open (Windows' privacy tracker
/// records LastUsedTimeStop = 0 while an app is recording). That usually means a call.
pub fn mic_in_use() -> bool {
    const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    any_recording(BASE) || any_recording(&format!(r"{BASE}\NonPackaged"))
}

fn any_recording(path: &str) -> bool {
    unsafe {
        let p = wide(path);
        let mut key: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, p.as_ptr(), 0, KEY_READ, &mut key) != ERROR_SUCCESS {
            return false;
        }
        let mut found = false;
        let mut i = 0u32;
        loop {
            let mut name = [0u16; 512];
            let mut len = name.len() as u32;
            let r = RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut());
            if r != ERROR_SUCCESS {
                break;
            }
            i += 1;
            let sub = &name[..=len as usize]; // includes the terminating zero
            if let (Some(start), Some(0)) = (reg_qword(key, sub, "LastUsedTimeStart"), reg_qword(key, sub, "LastUsedTimeStop")) {
                if start > 0 {
                    found = true;
                    break;
                }
            }
        }
        RegCloseKey(key);
        found
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Tock";

pub fn exe_path() -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

pub fn launch_at_login() -> bool {
    let (k, v) = (wide(RUN_KEY), wide(RUN_VALUE));
    let mut size = 0u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size) };
    r == ERROR_SUCCESS
}

pub fn set_launch_at_login(on: bool) {
    let (k, v) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        if on {
            let cmd = wide(&format!("\"{}\" --tray", exe_path()));
            RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), REG_SZ, cmd.as_ptr() as _, (cmd.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr());
        }
    }
}

/// True when apps use the light theme (for the Tock window).
pub fn light_apps() -> bool {
    reg_dword(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme")
        != Some(0)
}

/// True when the taskbar uses the light theme (so the tray icon should be dark).
pub fn light_taskbar() -> bool {
    reg_dword(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme")
        == Some(1)
}

/// Current process memory (private bytes) for the menu's info line.
pub fn private_bytes() -> usize {
    #[repr(C)]
    struct Pmc {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn K32GetProcessMemoryInfo(process: HANDLE, pmc: *mut Pmc, cb: u32) -> BOOL;
        fn GetCurrentProcess() -> HANDLE;
    }
    unsafe {
        let mut p: Pmc = std::mem::zeroed();
        p.cb = std::mem::size_of::<Pmc>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut p, p.cb) != 0 {
            p.private_usage
        } else {
            0
        }
    }
}

/// Trims the working set after startup and after re-synthesising (RAM goes back to the OS).
pub fn trim_memory() {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetProcessWorkingSetSize(process: HANDLE, min: usize, max: usize) -> BOOL;
        fn GetCurrentProcess() -> HANDLE;
    }
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

// ---------------------------------------------------------------- Windows 10 compatibility
// Per-monitor DPI functions arrived in later Windows 10 builds (1607/1703). Loading them at
// runtime keeps the exe starting on every Windows 10 version, with older fallbacks.

use windows_sys::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, LOGPIXELSX};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

unsafe fn proc_addr(dll: &str, name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    let lib = LoadLibraryW(wide(dll).as_ptr());
    if lib.is_null() {
        return None;
    }
    GetProcAddress(lib, name.as_ptr())
}

/// Best available DPI awareness: per-monitor v2 (1703+), per-monitor (8.1+), or system.
pub fn set_dpi_awareness() {
    unsafe {
        if let Some(f) = proc_addr("user32.dll", b"SetProcessDpiAwarenessContext\0") {
            let f: unsafe extern "system" fn(isize) -> BOOL = std::mem::transmute(f);
            if f(-4) != 0 {
                return;
            }
        }
        if let Some(f) = proc_addr("shcore.dll", b"SetProcessDpiAwareness\0") {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            if f(2) == 0 {
                return;
            }
        }
        if let Some(f) = proc_addr("user32.dll", b"SetProcessDPIAware\0") {
            let f: unsafe extern "system" fn() -> BOOL = std::mem::transmute(f);
            f();
        }
    }
}

/// DPI of the monitor the window is on (1607+), else the system DPI.
pub fn dpi_for_window(hwnd: HWND) -> u32 {
    unsafe {
        if let Some(f) = proc_addr("user32.dll", b"GetDpiForWindow\0") {
            let f: unsafe extern "system" fn(HWND) -> u32 = std::mem::transmute(f);
            let d = f(hwnd);
            if d > 0 {
                return d;
            }
        }
        let dc = GetDC(null_mut());
        let d = GetDeviceCaps(dc, LOGPIXELSX as _);
        ReleaseDC(null_mut(), dc);
        if d > 0 { d as u32 } else { 96 }
    }
}

/// Client size to window size for a DPI (1607+), else the classic call.
pub fn adjust_window_rect(r: &mut RECT, style: u32, dpi: u32) {
    unsafe {
        if let Some(f) = proc_addr("user32.dll", b"AdjustWindowRectExForDpi\0") {
            let f: unsafe extern "system" fn(*mut RECT, u32, BOOL, u32, u32) -> BOOL = std::mem::transmute(f);
            if f(r, style, 0, 0, dpi) != 0 {
                return;
            }
        }
        windows_sys::Win32::UI::WindowsAndMessaging::AdjustWindowRectEx(r, style, 0, 0);
    }
}
