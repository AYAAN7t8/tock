//! Drawing through the GDI+ flat API (built into every Windows since XP), straight into a
//! 32-bit premultiplied-alpha buffer. Shapes and text are anti-aliased and carry real alpha,
//! so surfaces can be partly see-through over the Windows 11 acrylic backdrop.

use std::ffi::c_void;
use std::sync::Once;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{HDC, HFONT, SelectObject};

#[repr(C)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

windows_targets::link!("gdiplus.dll" "system" fn GdiplusStartup(token: *mut usize, input: *const StartupInput, output: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipCreateBitmapFromScan0(w: i32, h: i32, stride: i32, format: i32, scan0: *mut u8, bitmap: *mut *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipGetImageGraphicsContext(image: *mut c_void, graphics: *mut *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDisposeImage(image: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDeleteGraphics(graphics: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipFlush(graphics: *mut c_void, intention: i32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipGraphicsClear(graphics: *mut c_void, color: u32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipSetSmoothingMode(graphics: *mut c_void, mode: i32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipSetPixelOffsetMode(graphics: *mut c_void, mode: i32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipSetTextRenderingHint(graphics: *mut c_void, mode: i32) -> i32);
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
windows_targets::link!("gdiplus.dll" "system" fn GdipCreateFontFromDC(hdc: HDC, font: *mut *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDeleteFont(font: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipCreateStringFormat(attributes: i32, language: u16, format: *mut *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDeleteStringFormat(format: *mut c_void) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipSetStringFormatAlign(format: *mut c_void, align: i32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipSetStringFormatLineAlign(format: *mut c_void, align: i32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipSetStringFormatTrimming(format: *mut c_void, trimming: i32) -> i32);
windows_targets::link!("gdiplus.dll" "system" fn GdipDrawString(graphics: *mut c_void, text: *const u16, len: i32, font: *const c_void, layout: *const RectF, format: *const c_void, brush: *const c_void) -> i32);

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

/// COLORREF (0x00BBGGRR) + alpha -> GDI+ ARGB.
fn argb(c: u32, a: u8) -> u32 {
    ((a as u32) << 24) | ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
}

pub struct Canvas {
    g: *mut c_void,
    bmp: *mut c_void,
    fmt: *mut c_void,
}

impl Canvas {
    /// Draws into a top-down 32bpp DIB (premultiplied ARGB) of `w` x `h` pixels at `bits`.
    pub fn from_bits(bits: *mut u8, w: i32, h: i32) -> Self {
        startup();
        let (mut g, mut bmp, mut fmt) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        unsafe {
            GdipCreateBitmapFromScan0(w, h, w * 4, 0xE200B, bits, &mut bmp); // PixelFormat32bppPARGB
            GdipGetImageGraphicsContext(bmp, &mut g);
            GdipSetSmoothingMode(g, 4); // anti-alias
            GdipSetPixelOffsetMode(g, 4); // half-pixel offset: crisp edges
            GdipSetTextRenderingHint(g, 4); // grayscale AA keeps correct alpha over the backdrop
            GdipCreateStringFormat(0x1000 | 0x4000, 0, &mut fmt); // no wrap, no clip
            GdipSetStringFormatLineAlign(fmt, 1);
            GdipSetStringFormatTrimming(fmt, 3); // ellipsis
        }
        Canvas { g, bmp, fmt }
    }

    pub fn clear(&self, color: u32, a: u8) {
        unsafe { GdipGraphicsClear(self.g, argb(color, a)) };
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
        self.round_a(x, y, w, h, r, color, 255);
    }

    pub fn round_a(&self, x: i32, y: i32, w: i32, h: i32, r: f32, color: u32, a: u8) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let p = Self::path(x as f32, y as f32, w as f32, h as f32, r);
            let mut b = std::ptr::null_mut();
            GdipCreateSolidFill(argb(color, a), &mut b);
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
            GdipCreatePen1(argb(color, 255), width, 2, &mut pen);
            GdipDrawPath(self.g, pen, p);
            GdipDeletePen(pen);
            GdipDeletePath(p);
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, radius: f32, color: u32) {
        unsafe {
            let mut b = std::ptr::null_mut();
            GdipCreateSolidFill(argb(color, 255), &mut b);
            GdipFillEllipse(self.g, b, cx - radius, cy - radius, radius * 2.0, radius * 2.0);
            GdipDeleteBrush(b);
        }
    }

    /// Single-line text, vertically centred in `r`. `flags` takes GDI DT_CENTER / DT_RIGHT.
    pub fn text(&self, dc: HDC, text: &str, r: RECT, font: HFONT, color: u32, flags: u32) {
        unsafe {
            let of = SelectObject(dc, font);
            let mut f = std::ptr::null_mut();
            GdipCreateFontFromDC(dc, &mut f);
            SelectObject(dc, of);
            if f.is_null() {
                return;
            }
            let align = if flags & 0x1 != 0 { 1 } else if flags & 0x2 != 0 { 2 } else { 0 };
            GdipSetStringFormatAlign(self.fmt, align);
            let mut b = std::ptr::null_mut();
            GdipCreateSolidFill(argb(color, 255), &mut b);
            let w: Vec<u16> = text.encode_utf16().collect();
            let lay = RectF { x: r.left as f32, y: r.top as f32, w: (r.right - r.left) as f32, h: (r.bottom - r.top) as f32 };
            GdipDrawString(self.g, w.as_ptr(), w.len() as i32, f, &lay, self.fmt, b);
            GdipDeleteBrush(b);
            GdipDeleteFont(f);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            GdipFlush(self.g, 1);
            GdipDeleteStringFormat(self.fmt);
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.bmp);
        }
    }
}
