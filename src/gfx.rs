//! Anti-aliased shapes through the GDI+ flat API (built into every Windows since XP).
//! Text stays on GDI, which gives the system's ClearType rendering.

use std::ffi::c_void;
use std::sync::Once;
use windows_sys::Win32::Graphics::Gdi::HDC;

windows_targets::link!("gdiplus.dll" "system" fn GdiplusStartup(token: *mut usize, input: *const StartupInput, output: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipCreateFromHDC(hdc: HDC, graphics: *mut *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDeleteGraphics(graphics: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipSetSmoothingMode(graphics: *mut c_void, mode: i32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipSetPixelOffsetMode(graphics: *mut c_void, mode: i32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDeleteBrush(brush: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDeletePen(pen: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipCreatePath(fill_mode: i32, path: *mut *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDeletePath(path: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipAddPathArc(path: *mut c_void, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipClosePathFigure(path: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipFillPath(graphics: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDrawPath(graphics: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipFillEllipse(graphics: *mut c_void, brush: *mut c_void, x: f32, y: f32, w: f32, h: f32) -> i32);

#[repr(C)]
pub struct StartupInput {
    version: u32,
    debug_callback: usize,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

static START: Once = Once::new();

fn startup() {
    START.call_once(|| unsafe {
        let mut token = 0usize;
        let input = StartupInput { version: 1, debug_callback: 0, suppress_background_thread: 0, suppress_external_codecs: 1 };
        GdiplusStartup(&mut token, &input, std::ptr::null_mut());
    });
}

/// COLORREF (0x00BBGGRR) -> GDI+ ARGB.
fn argb(c: u32) -> u32 {
    0xFF00_0000 | ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
}

pub struct Canvas {
    g: *mut c_void,
}

impl Canvas {
    pub fn new(hdc: HDC) -> Self {
        startup();
        let mut g = std::ptr::null_mut();
        unsafe {
            GdipCreateFromHDC(hdc, &mut g);
            GdipSetSmoothingMode(g, 4); // anti-alias
            GdipSetPixelOffsetMode(g, 4); // half-pixel offset: crisp edges
        }
        Canvas { g }
    }

    unsafe fn path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut c_void {
        let mut p = std::ptr::null_mut();
        GdipCreatePath(0, &mut p);
        let d = (r * 2.0).min(w).min(h).max(0.5);
        GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(p);
        p
    }

    pub fn round(&self, x: i32, y: i32, w: i32, h: i32, r: f32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let p = Self::path(x as f32, y as f32, w as f32, h as f32, r);
            let mut b = std::ptr::null_mut();
            GdipCreateSolidFill(argb(color), &mut b);
            GdipFillPath(self.g, b, p);
            GdipDeleteBrush(b);
            GdipDeletePath(p);
        }
    }

    pub fn outline(&self, x: i32, y: i32, w: i32, h: i32, r: f32, color: u32, width: f32) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let i = width / 2.0;
            let p = Self::path(x as f32 + i, y as f32 + i, w as f32 - width, h as f32 - width, (r - i).max(0.5));
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(argb(color), width, 2, &mut pen);
            GdipDrawPath(self.g, pen, p);
            GdipDeletePen(pen);
            GdipDeletePath(p);
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, radius: f32, color: u32) {
        unsafe {
            let mut b = std::ptr::null_mut();
            GdipCreateSolidFill(argb(color), &mut b);
            GdipFillEllipse(self.g, b, cx - radius, cy - radius, radius * 2.0, radius * 2.0);
            GdipDeleteBrush(b);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.g) };
    }
}
