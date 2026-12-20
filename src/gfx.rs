//! Thin GDI+ wrapper used by the native UI.
//!
//! All drawing targets one top-down 32-bpp DIB section (double buffer), with logical 96-DPI
//! coordinates mapped through a world-transform scale. Fonts and font families are cached.
//! Only the GDI+ flat functions listed in assets/win/gdiplus.def are imported.

#![allow(clippy::too_many_arguments)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};

pub type GpStatus = i32;
pub type GpGraphics = *mut c_void;
type GpBrush = *mut c_void;
type GpPen = *mut c_void;
type GpPath = *mut c_void;
type GpFont = *mut c_void;
type GpFontFamily = *mut c_void;
type GpStringFormat = *mut c_void;

#[repr(C)]
struct GdiplusStartupInput {
    version: u32,
    debug_event_callback: *mut c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px <= self.x + self.w && py <= self.y + self.h
    }
    pub fn from_ltrb(l: f32, t: f32, r: f32, b: f32) -> Self {
        Self { x: l, y: t, w: (r - l).max(0.0), h: (b - t).max(0.0) }
    }
}

/// Straight-alpha blend of two `0xRRGGBB` colors (t=0 -> a, t=1 -> b).
pub fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let ca = ((a >> shift) & 0xFF) as f32;
        let cb = ((b >> shift) & 0xFF) as f32;
        (ca + (cb - ca) * t).round().clamp(0.0, 255.0) as u32
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// Lighten (t > 0, toward white) or darken (t < 0, toward black) an RGB color.
pub fn shade(rgb: u32, t: f32) -> u32 {
    if t >= 0.0 {
        mix_rgb(rgb, 0xFFFFFF, t)
    } else {
        mix_rgb(rgb, 0x000000, -t)
    }
}

/// Readable foreground color (near-black or white) for text drawn over `bg`.
pub fn text_on(bg: u32) -> u32 {
    let f = |shift: u32| -> f32 {
        let v = ((bg >> shift) & 0xFF) as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let lum = 0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0);
    if lum > 0.36 { 0x0E1014 } else { 0xFFFFFF }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const GdiplusStartupInput, output: *mut c_void) -> GpStatus;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateFromHDC(hdc: HDC, graphics: *mut GpGraphics) -> GpStatus;
    fn GdipDeleteGraphics(graphics: GpGraphics) -> GpStatus;
    fn GdipCreateBitmapFromHBITMAP(bitmap: HBITMAP, palette: *mut c_void, image: *mut *mut c_void) -> GpStatus;
    fn GdipSaveImageToFile(image: *mut c_void, filename: *const u16, clsid_encoder: *const Guid, encoder_params: *const c_void) -> GpStatus;
    fn GdipDisposeImage(image: *mut c_void) -> GpStatus;
    fn GdipSetSmoothingMode(graphics: GpGraphics, mode: i32) -> GpStatus;
    fn GdipSetPixelOffsetMode(graphics: GpGraphics, mode: i32) -> GpStatus;
    fn GdipSetTextRenderingHint(graphics: GpGraphics, hint: i32) -> GpStatus;
    fn GdipSetInterpolationMode(graphics: GpGraphics, mode: i32) -> GpStatus;
    fn GdipScaleWorldTransform(graphics: GpGraphics, sx: f32, sy: f32, order: i32) -> GpStatus;
    fn GdipTranslateWorldTransform(graphics: GpGraphics, dx: f32, dy: f32, order: i32) -> GpStatus;
    fn GdipSetClipRect(graphics: GpGraphics, x: f32, y: f32, w: f32, h: f32, combine: i32) -> GpStatus;
    fn GdipResetClip(graphics: GpGraphics) -> GpStatus;
    fn GdipResetWorldTransform(graphics: GpGraphics) -> GpStatus;

    fn GdipCreateSolidFill(color: u32, brush: *mut GpBrush) -> GpStatus;
    fn GdipDeleteBrush(brush: GpBrush) -> GpStatus;
    fn GdipCreateLineBrushFromRect(rect: *const RectF, c1: u32, c2: u32, mode: i32, wrap: i32, brush: *mut GpBrush) -> GpStatus;

    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut GpPen) -> GpStatus;
    fn GdipDeletePen(pen: GpPen) -> GpStatus;

    fn GdipCreatePath(fill_mode: i32, path: *mut GpPath) -> GpStatus;
    fn GdipDeletePath(path: GpPath) -> GpStatus;
    fn GdipAddPathArc(path: GpPath, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) -> GpStatus;
    fn GdipAddPathLine(path: GpPath, x1: f32, y1: f32, x2: f32, y2: f32) -> GpStatus;
    fn GdipClosePathFigure(path: GpPath) -> GpStatus;

    fn GdipFillRectangle(graphics: GpGraphics, brush: GpBrush, x: f32, y: f32, w: f32, h: f32) -> GpStatus;
    fn GdipFillEllipse(graphics: GpGraphics, brush: GpBrush, x: f32, y: f32, w: f32, h: f32) -> GpStatus;
    fn GdipFillPath(graphics: GpGraphics, brush: GpBrush, path: GpPath) -> GpStatus;
    fn GdipDrawLine(graphics: GpGraphics, pen: GpPen, x1: f32, y1: f32, x2: f32, y2: f32) -> GpStatus;
    fn GdipDrawEllipse(graphics: GpGraphics, pen: GpPen, x: f32, y: f32, w: f32, h: f32) -> GpStatus;
    fn GdipDrawPath(graphics: GpGraphics, pen: GpPen, path: GpPath) -> GpStatus;

    fn GdipCreateFontFamilyFromName(name: *const u16, collection: *mut c_void, family: *mut GpFontFamily) -> GpStatus;
    fn GdipDeleteFontFamily(family: GpFontFamily) -> GpStatus;
    fn GdipCreateFont(family: GpFontFamily, em_size: f32, style: i32, unit: i32, font: *mut GpFont) -> GpStatus;
    fn GdipDeleteFont(font: GpFont) -> GpStatus;
    fn GdipStringFormatGetGenericTypographic(format: *mut GpStringFormat) -> GpStatus;
    fn GdipDeleteStringFormat(format: GpStringFormat) -> GpStatus;
    fn GdipSetStringFormatAlign(format: GpStringFormat, align: i32) -> GpStatus;
    fn GdipSetStringFormatLineAlign(format: GpStringFormat, align: i32) -> GpStatus;
    fn GdipSetStringFormatFlags(format: GpStringFormat, flags: i32) -> GpStatus;
    fn GdipSetStringFormatTrimming(format: GpStringFormat, trimming: i32) -> GpStatus;
    fn GdipDrawString(
        graphics: GpGraphics,
        string: *const u16,
        length: i32,
        font: GpFont,
        layout: *const RectF,
        format: GpStringFormat,
        brush: GpBrush,
    ) -> GpStatus;
    fn GdipMeasureString(
        graphics: GpGraphics,
        string: *const u16,
        length: i32,
        font: GpFont,
        layout: *const RectF,
        format: GpStringFormat,
        bounding: *mut RectF,
        codepoints: *mut i32,
        lines: *mut i32,
    ) -> GpStatus;
}

const UNIT_WORLD: i32 = 0;
const UNIT_PIXEL: i32 = 2;
const MATRIX_PREPEND: i32 = 0;
const MATRIX_APPEND: i32 = 1;
const FILL_WINDING: i32 = 1;
const COMBINE_REPLACE: i32 = 0;
const COMBINE_INTERSECT: i32 = 1;

const SMOOTHING_ANTIALIAS: i32 = 4;
const PIXEL_OFFSET_HALF: i32 = 4;
const INTERPOLATION_BICUBIC: i32 = 4;
const TEXT_HINT_CLEARTYPE_GRIDFIT: i32 = 5;
const TEXT_HINT_ANTIALIAS_GRIDFIT: i32 = 3;

const GRADIENT_VERTICAL: i32 = 1;
// WrapModeTile. WrapModeClamp (4) makes GdipCreateLineBrushFromRect fail with
// InvalidParameter on current GDI+, and the brush rect always matches the shape,
// so tiling has no visible effect.
const WRAP_CLAMP: i32 = 0;

const ALIGN_NEAR: i32 = 0;
const ALIGN_CENTER: i32 = 1;
const ALIGN_FAR: i32 = 2;
const LINE_NEAR: i32 = 0;
const LINE_CENTER: i32 = 1;
const TRIM_NONE: i32 = 0;
const TRIM_ELLIPSIS_CHAR: i32 = 3;
const FLAG_NO_WRAP: i32 = 0x1000;
const FLAG_MEASURE_TRAILING: i32 = 0x0800;

/// GDI+ colors are ARGB. Callers pass either `0xAARRGGBB` or plain `0xRRGGBB`; plain colors
/// (alpha byte 0) are treated as fully opaque. Translucent colors always have alpha > 0.
#[inline]
fn op(c: u32) -> u32 {
    if (c >> 24) == 0 {
        c | 0xFF00_0000
    } else {
        c
    }
}

/// Treat plain 0xRRGGBB values as opaque; explicit overlays use `a(rgb, alpha)` with alpha > 0.
#[inline]
fn col(c: u32) -> u32 {
    if (c >> 24) == 0 {
        c | 0xFF00_0000
    } else {
        c
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Align {
    Near,
    Center,
    Far,
}

impl Align {
    fn gdip(self) -> i32 {
        match self {
            Align::Near => ALIGN_NEAR,
            Align::Center => ALIGN_CENTER,
            Align::Far => ALIGN_FAR,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    Ui,
    Mono,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FontKey {
    family: Family,
    size_x10: u32,
    bold: bool,
}

struct BackBuffer {
    hdc: HDC,
    hbmp: HBITMAP,
    old_bmp: HGDIOBJ,
    width: i32,
    height: i32,
}

impl BackBuffer {
    fn new(hwnd: HWND, width: i32, height: i32) -> Option<Self> {
        unsafe {
            let screen_dc = windows_sys::Win32::Graphics::Gdi::GetDC(hwnd);
            let hdc = CreateCompatibleDC(screen_dc);
            if screen_dc.is_null() == false {
                windows_sys::Win32::Graphics::Gdi::ReleaseDC(hwnd, screen_dc);
            }
            if hdc.is_null() {
                return None;
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width.max(1),
                biHeight: -height.max(1), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0, // BI_RGB
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut c_void = ptr::null_mut();
            let hbmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            if hbmp.is_null() {
                DeleteDC(hdc);
                return None;
            }
            let old_bmp = SelectObject(hdc, hbmp);
            Some(Self { hdc, hbmp, old_bmp, width: width.max(1), height: height.max(1) })
        }
    }
}

impl Drop for BackBuffer {
    fn drop(&mut self) {
        unsafe {
            if !self.old_bmp.is_null() {
                SelectObject(self.hdc, self.old_bmp);
            }
            if !self.hbmp.is_null() {
                DeleteObject(self.hbmp);
            }
            if !self.hdc.is_null() {
                DeleteDC(self.hdc);
            }
        }
    }
}

pub struct Gfx {
    token: usize,
    started: bool,
    hwnd: HWND,
    families: HashMap<Family, (GpFontFamily, bool)>, // (family, bold_is_synthetic_ok)
    fonts: HashMap<FontKey, GpFont>,
    buffer: Option<BackBuffer>,
    pub scale: f32,
    pub phys_w: i32,
    pub phys_h: i32,
    pub logical_w: f32,
    pub logical_h: f32,
}

impl Gfx {
    pub fn new(hwnd: HWND, dpi: u32, phys_w: i32, phys_h: i32) -> Self {
        let mut token = 0usize;
        let input = GdiplusStartupInput {
            version: 1,
            debug_event_callback: ptr::null_mut(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        let started = unsafe { GdiplusStartup(&mut token, &input, ptr::null_mut()) == 0 };
        let mut g = Self {
            token,
            started,
            hwnd,
            families: HashMap::new(),
            fonts: HashMap::new(),
            buffer: None,
            scale: 1.0,
            phys_w: 0,
            phys_h: 0,
            logical_w: 0.0,
            logical_h: 0.0,
        };
        g.set_dpi(dpi);
        g.ensure_buffer(phys_w, phys_h);
        g
    }

    pub fn is_ready(&self) -> bool {
        self.started && self.buffer.is_some()
    }

    pub fn set_dpi(&mut self, dpi: u32) {
        let dpi = if dpi == 0 { 96 } else { dpi.clamp(72, 480) };
        self.scale = dpi as f32 / 96.0;
        if let Some(bb) = &self.buffer {
            self.logical_w = bb.width as f32 / self.scale;
            self.logical_h = bb.height as f32 / self.scale;
        }
    }

    /// Recreate the back buffer if the physical client size changed.
    pub fn ensure_buffer(&mut self, phys_w: i32, phys_h: i32) -> bool {
        let phys_w = phys_w.max(1);
        let phys_h = phys_h.max(1);
        if self.phys_w == phys_w && self.phys_h == phys_h && self.buffer.is_some() {
            return false;
        }
        self.buffer = None;
        self.phys_w = phys_w;
        self.phys_h = phys_h;
        self.logical_w = phys_w as f32 / self.scale;
        self.logical_h = phys_h as f32 / self.scale;
        self.buffer = BackBuffer::new(self.hwnd, phys_w, phys_h);
        true
    }

    fn family(&mut self, family: Family) -> GpFontFamily {
        if let Some((f, _)) = self.families.get(&family) {
            return *f;
        }
        let (primary, fallback, synthetic_bold_ok) = match family {
            Family::Ui => ("Segoe UI", "Arial", true),
            Family::Mono => ("Consolas", "Segoe UI", true),
        };
        let mut handle: GpFontFamily = ptr::null_mut();
        for name in [primary, fallback] {
            let w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let status = unsafe { GdipCreateFontFamilyFromName(w.as_ptr(), ptr::null_mut(), &mut handle) };
            if status == 0 && !handle.is_null() {
                break;
            }
            handle = ptr::null_mut();
        }
        self.families.insert(family, (handle, synthetic_bold_ok));
        handle
    }

    fn font(&mut self, family: Family, size_px: f32, bold: bool) -> GpFont {
        let size_x10 = (size_px * 10.0).round().clamp(10.0, 4000.0) as u32;
        let key = FontKey { family, size_x10, bold };
        if let Some(&f) = self.fonts.get(&key) {
            return f;
        }
        let fam = self.family(family);
        let mut font: GpFont = ptr::null_mut();
        if !fam.is_null() {
            unsafe {
                GdipCreateFont(fam, size_x10 as f32 / 10.0, if bold { 1 } else { 0 }, UNIT_PIXEL, &mut font);
            }
        }
        self.fonts.insert(key, font);
        font
    }

    /// Create the GpGraphics wired to the back buffer with the DPI world transform applied.
    pub fn begin(&mut self) -> Option<GpGraphics> {
        let bb = self.buffer.as_ref()?;
        let mut g: GpGraphics = ptr::null_mut();
        unsafe {
            if GdipCreateFromHDC(bb.hdc, &mut g) != 0 || g.is_null() {
                return None;
            }
            GdipSetSmoothingMode(g, SMOOTHING_ANTIALIAS);
            GdipSetPixelOffsetMode(g, PIXEL_OFFSET_HALF);
            GdipSetInterpolationMode(g, INTERPOLATION_BICUBIC);
            GdipSetTextRenderingHint(g, TEXT_HINT_CLEARTYPE_GRIDFIT);
            GdipScaleWorldTransform(g, self.scale, self.scale, MATRIX_PREPEND);
        }
        Some(g)
    }

    /// Copy the finished back buffer to the window DC and release GpGraphics.
    pub fn end(&mut self, g: GpGraphics, window_hdc: HDC) {
        unsafe {
            GdipDeleteGraphics(g);
            if let Some(bb) = &self.buffer {
                if !window_hdc.is_null() {
                    BitBlt(window_hdc, 0, 0, bb.width, bb.height, bb.hdc, 0, 0, SRCCOPY);
                }
            }
        }
    }

    /// Release GpGraphics without presenting: keeps the painted back buffer for [`Self::save_png`].
    pub fn end_offscreen(&mut self, g: GpGraphics) {
        unsafe {
            GdipDeleteGraphics(g);
        }
    }

    /// Save the painted back buffer to a PNG file. Used by headless rendering (`--shot`).
    pub fn save_png(&self, path: &std::path::Path) -> bool {
        use std::os::windows::ffi::OsStrExt;
        let Some(bb) = &self.buffer else {
            return false;
        };
        // PNG encoder CLSID {557CF406-1A04-11D3-9A73-0000F81EF32E}.
        let png = Guid {
            data1: 0x557CF406,
            data2: 0x1A04,
            data3: 0x11D3,
            data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
        };
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        unsafe {
            let mut image: *mut c_void = ptr::null_mut();
            if GdipCreateBitmapFromHBITMAP(bb.hbmp, ptr::null_mut(), &mut image) != 0 || image.is_null() {
                return false;
            }
            let status = GdipSaveImageToFile(image, wide.as_ptr(), &png, ptr::null());
            GdipDisposeImage(image);
            status == 0
        }
    }

    // ---- primitives (logical coordinates) ------------------------------------------------

    pub fn clear(&self, g: GpGraphics, rgb: u32) {
        self.fill_rect(g, RectF::new(0.0, 0.0, self.logical_w + 2.0, self.logical_h + 2.0), rgb);
    }

    pub fn fill_rect(&self, g: GpGraphics, r: RectF, color: u32) {
        unsafe {
            let mut b: GpBrush = ptr::null_mut();
            if GdipCreateSolidFill(col(color), &mut b) == 0 {
                GdipFillRectangle(g, b, r.x, r.y, r.w, r.h);
                GdipDeleteBrush(b);
            }
        }
    }

    fn rounded_path(&self, r: RectF, radius: f32) -> GpPath {
        let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
        unsafe {
            let mut path: GpPath = ptr::null_mut();
            if GdipCreatePath(FILL_WINDING, &mut path) != 0 || path.is_null() {
                return ptr::null_mut();
            }
            if rad < 0.01 {
                GdipAddPathLine(path, r.x, r.y, r.x + r.w, r.y);
                GdipAddPathLine(path, r.x + r.w, r.y, r.x + r.w, r.y + r.h);
                GdipAddPathLine(path, r.x + r.w, r.y + r.h, r.x, r.y + r.h);
                GdipAddPathLine(path, r.x, r.y + r.h, r.x, r.y);
            } else {
                let d = 2.0 * rad;
                let (x, y, w, h) = (r.x, r.y, r.w, r.h);
                GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
                GdipAddPathLine(path, x + rad, y, x + w - rad, y);
                GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
                GdipAddPathLine(path, x + w, y + rad, x + w, y + h - rad);
                GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
                GdipAddPathLine(path, x + w - rad, y + h, x + rad, y + h);
                GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
                GdipAddPathLine(path, x, y + h - rad, x, y + rad);
            }
            GdipClosePathFigure(path);
            path
        }
    }

    pub fn fill_round(&self, g: GpGraphics, r: RectF, radius: f32, color: u32) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        unsafe {
            let mut b: GpBrush = ptr::null_mut();
            if GdipCreateSolidFill(op(color), &mut b) == 0 {
                let path = self.rounded_path(r, radius);
                if !path.is_null() {
                    GdipFillPath(g, b, path);
                    GdipDeletePath(path);
                }
                GdipDeleteBrush(b);
            }
        }
    }

    pub fn fill_round_gradient(&self, g: GpGraphics, r: RectF, radius: f32, top: u32, bottom: u32) {
        unsafe {
            let path = self.rounded_path(r, radius);
            if path.is_null() {
                return;
            }
            let mut b: GpBrush = ptr::null_mut();
            let gr = RectF::new(r.x, r.y, r.w.max(1.0), r.h.max(1.0));
            if GdipCreateLineBrushFromRect(&gr, col(top), col(bottom), GRADIENT_VERTICAL, WRAP_CLAMP, &mut b) == 0 {
                GdipFillPath(g, b, path);
                GdipDeleteBrush(b);
            } else {
                // Fallback: solid fill so the shape is never invisible.
                let mut s: GpBrush = ptr::null_mut();
                if GdipCreateSolidFill(col(top), &mut s) == 0 {
                    GdipFillPath(g, s, path);
                    GdipDeleteBrush(s);
                }
            }
            GdipDeletePath(path);
        }
    }

    pub fn stroke_round(&self, g: GpGraphics, r: RectF, radius: f32, color: u32, width: f32) {
        unsafe {
            let path = self.rounded_path(r, radius);
            if path.is_null() {
                return;
            }
            let mut p: GpPen = ptr::null_mut();
            if GdipCreatePen1(col(color), width, UNIT_WORLD, &mut p) == 0 {
                GdipDrawPath(g, p, path);
                GdipDeletePen(p);
            }
            GdipDeletePath(path);
        }
    }

    pub fn fill_circle(&self, g: GpGraphics, cx: f32, cy: f32, radius: f32, color: u32) {
        unsafe {
            let mut b: GpBrush = ptr::null_mut();
            if GdipCreateSolidFill(col(color), &mut b) == 0 {
                GdipFillEllipse(g, b, cx - radius, cy - radius, radius * 2.0, radius * 2.0);
                GdipDeleteBrush(b);
            }
        }
    }

    pub fn stroke_circle(&self, g: GpGraphics, cx: f32, cy: f32, radius: f32, color: u32, width: f32) {
        unsafe {
            let mut p: GpPen = ptr::null_mut();
            if GdipCreatePen1(op(color), width, UNIT_WORLD, &mut p) == 0 {
                GdipDrawEllipse(g, p, cx - radius, cy - radius, radius * 2.0, radius * 2.0);
                GdipDeletePen(p);
            }
        }
    }

    pub fn line(&self, g: GpGraphics, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, width: f32) {
        unsafe {
            let mut p: GpPen = ptr::null_mut();
            if GdipCreatePen1(col(color), width, UNIT_WORLD, &mut p) == 0 {
                GdipDrawLine(g, p, x1, y1, x2, y2);
                GdipDeletePen(p);
            }
        }
    }

    /// Filled triangle (used for the play icon and keycap accents).
    pub fn fill_triangle(&self, g: GpGraphics, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: u32) {
        unsafe {
            let mut path: GpPath = ptr::null_mut();
            if GdipCreatePath(FILL_WINDING, &mut path) != 0 || path.is_null() {
                return;
            }
            GdipAddPathLine(path, a.0, a.1, b.0, b.1);
            GdipAddPathLine(path, b.0, b.1, c.0, c.1);
            GdipAddPathLine(path, c.0, c.1, a.0, a.1);
            GdipClosePathFigure(path);
            let mut brush: GpBrush = ptr::null_mut();
            if GdipCreateSolidFill(col(color), &mut brush) == 0 {
                GdipFillPath(g, brush, path);
                GdipDeleteBrush(brush);
            }
            GdipDeletePath(path);
        }
    }

    /// Stroke an arc given in degrees (GDI+ convention: 0° = +x, clockwise positive).
    pub fn stroke_arc(&self, g: GpGraphics, cx: f32, cy: f32, radius: f32, start_deg: f32, sweep_deg: f32, color: u32, width: f32) {
        unsafe {
            let mut path: GpPath = ptr::null_mut();
            if GdipCreatePath(FILL_WINDING, &mut path) != 0 || path.is_null() {
                return;
            }
            GdipAddPathArc(path, cx - radius, cy - radius, radius * 2.0, radius * 2.0, start_deg, sweep_deg);
            let mut pen: GpPen = ptr::null_mut();
            if GdipCreatePen1(col(color), width, UNIT_WORLD, &mut pen) == 0 {
                GdipDrawPath(g, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    /// Fill a set of axis-aligned rounded rects using one solid brush and one path (waveform bars).
    pub fn fill_round_bars(&self, g: GpGraphics, bars: &[(RectF, f32)], color: u32) {
        if bars.is_empty() {
            return;
        }
        unsafe {
            let mut brush: GpBrush = ptr::null_mut();
            if GdipCreateSolidFill(col(color), &mut brush) != 0 {
                return;
            }
            for (r, rad) in bars {
                let path = self.rounded_path(*r, *rad);
                if !path.is_null() {
                    GdipFillPath(g, brush, path);
                    GdipDeletePath(path);
                }
            }
            GdipDeleteBrush(brush);
        }
    }

    /// Clip subsequent drawing to a logical rect (intersected with the existing clip).
    pub fn push_clip(&self, g: GpGraphics, r: RectF) {
        unsafe {
            GdipSetClipRect(g, r.x, r.y, r.w, r.h, COMBINE_INTERSECT);
        }
    }

    /// Reset clipping and restore the DPI world transform (used after nested clips).
    pub fn reset_clip(&self, g: GpGraphics) {
        unsafe {
            GdipResetClip(g);
            GdipResetWorldTransform(g);
            GdipScaleWorldTransform(g, self.scale, self.scale, MATRIX_PREPEND);
        }
    }

    // ---- text ----------------------------------------------------------------------------

    fn make_format(&self, align: i32, vcenter: bool, wrap: bool, ellipsis: bool, measure: bool) -> GpStringFormat {
        let mut fmt: GpStringFormat = ptr::null_mut();
        unsafe {
            if GdipStringFormatGetGenericTypographic(&mut fmt) != 0 || fmt.is_null() {
                return ptr::null_mut();
            }
            GdipSetStringFormatAlign(fmt, align);
            GdipSetStringFormatLineAlign(fmt, if vcenter { LINE_CENTER } else { LINE_NEAR });
            let mut flags = 0i32;
            if !wrap {
                flags |= FLAG_NO_WRAP;
            }
            if ellipsis || measure {
                flags |= FLAG_MEASURE_TRAILING;
            }
            GdipSetStringFormatFlags(fmt, flags);
            GdipSetStringFormatTrimming(fmt, if ellipsis { TRIM_ELLIPSIS_CHAR } else { TRIM_NONE });
        }
        fmt
    }

    fn draw_text(
        &mut self,
        g: GpGraphics,
        text: &str,
        rect: RectF,
        family: Family,
        size_px: f32,
        bold: bool,
        color: u32,
        align: Align,
        vcenter: bool,
        wrap: bool,
        ellipsis: bool,
    ) {
        if text.is_empty() || rect.w <= 0.0 {
            return;
        }
        let font = self.font(family, size_px, bold);
        if font.is_null() {
            return;
        }
        let fmt = self.make_format(align.gdip(), vcenter, wrap, ellipsis, false);
        if fmt.is_null() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let mut brush: GpBrush = ptr::null_mut();
            if GdipCreateSolidFill(col(color), &mut brush) == 0 {
                GdipDrawString(g, wide.as_ptr(), wide.len() as i32, font, &rect, fmt, brush);
                GdipDeleteBrush(brush);
            }
            GdipDeleteStringFormat(fmt);
        }
    }

    /// Single-line text in a rect. With `vcenter` the glyph box is centered vertically.
    pub fn text(&mut self, g: GpGraphics, text: &str, rect: RectF, size_px: f32, bold: bool, color: u32, align: Align, vcenter: bool) {
        self.draw_text(g, text, rect, Family::Ui, size_px, bold, color, align, vcenter, false, false);
    }

    /// Single-line text with ellipsis if it overflows the rect.
    pub fn text_ellipsis(&mut self, g: GpGraphics, text: &str, rect: RectF, size_px: f32, bold: bool, color: u32, align: Align, vcenter: bool) {
        self.draw_text(g, text, rect, Family::Ui, size_px, bold, color, align, vcenter, false, true);
    }

    /// Monospace single-line text (technical readouts).
    pub fn mono(&mut self, g: GpGraphics, text: &str, rect: RectF, size_px: f32, bold: bool, color: u32, align: Align, vcenter: bool) {
        self.draw_text(g, text, rect, Family::Mono, size_px, bold, color, align, vcenter, false, false);
    }

    /// Word-wrapped paragraph inside `rect` (honors explicit newlines).
    pub fn paragraph(&mut self, g: GpGraphics, text: &str, rect: RectF, size_px: f32, bold: bool, color: u32, align: Align, line_spacing: f32) {
        if line_spacing.abs() < 0.01 {
            self.draw_text(g, text, rect, Family::Ui, size_px, bold, color, align, false, true, false);
            return;
        }
        // Manual line layout for custom leading: split explicit lines, then wrap by words using
        // measured widths. Used for the small multi-line credits copy.
        let mut y = rect.y;
        for raw_line in text.split('\n') {
            let words: Vec<&str> = raw_line.split_whitespace().collect();
            if words.is_empty() {
                y += size_px * line_spacing;
                continue;
            }
            let mut line = String::new();
            for w in words {
                let candidate = if line.is_empty() { w.to_string() } else { format!("{line} {w}") };
                let (cw, _) = self.measure(g, &candidate, Family::Ui, size_px, bold, None);
                if cw > rect.w && !line.is_empty() {
                    self.draw_text(g, &line, RectF::new(rect.x, y, rect.w, size_px * 2.0), Family::Ui, size_px, bold, color, align, false, false, false);
                    y += size_px * line_spacing;
                    line = w.to_string();
                } else {
                    line = candidate;
                }
            }
            if !line.is_empty() {
                self.draw_text(g, &line, RectF::new(rect.x, y, rect.w, size_px * 2.0), Family::Ui, size_px, bold, color, align, false, false, false);
                y += size_px * line_spacing;
            }
        }
    }

    /// Uppercase micro-label with manual letter-spacing. Returns total width.
    pub fn tracked(&mut self, g: GpGraphics, text: &str, x: f32, y: f32, h: f32, size_px: f32, bold: bool, color: u32, tracking: f32) -> f32 {
        let mut cx = x;
        for ch in text.chars() {
            let s = ch.to_string();
            let (w, _) = self.measure(g, &s, Family::Ui, size_px, bold, None);
            self.text(g, &s, RectF::new(cx, y, w + 4.0, h), size_px, bold, color, Align::Near, true);
            cx += w + tracking;
        }
        cx - x - if text.is_empty() { 0.0 } else { tracking }
    }

    pub fn measure_tracked(&mut self, g: GpGraphics, text: &str, size_px: f32, bold: bool, tracking: f32) -> f32 {
        let mut total = 0.0;
        for ch in text.chars() {
            let s = ch.to_string();
            let (w, _) = self.measure(g, &s, Family::Ui, size_px, bold, None);
            total += w + tracking;
        }
        (total - tracking).max(0.0)
    }

    /// Measure single-line text width and height. `wrap_width = Some(w)` word-wraps to that width.
    pub fn measure(&mut self, g: GpGraphics, text: &str, family: Family, size_px: f32, bold: bool, wrap_width: Option<f32>) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let font = self.font(family, size_px, bold);
        if font.is_null() {
            return (0.0, 0.0);
        }
        let wrap = wrap_width.is_some();
        let fmt = self.make_format(ALIGN_NEAR, false, wrap, false, true);
        if fmt.is_null() {
            return (0.0, 0.0);
        }
        let width = wrap_width.unwrap_or(100_000.0).max(1.0);
        let layout = RectF::new(0.0, 0.0, width, 100_000.0);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut bb = RectF::default();
        unsafe {
            GdipMeasureString(g, wide.as_ptr(), wide.len() as i32, font, &layout, fmt, &mut bb, ptr::null_mut(), ptr::null_mut());
            GdipDeleteStringFormat(fmt);
        }
        (bb.w.max(0.0), bb.h.max(0.0))
    }

    /// Word-wrap text to lines that fit `max_width` (also honors explicit newlines).
    pub fn wrap_lines(&mut self, g: GpGraphics, text: &str, size_px: f32, bold: bool, max_width: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for raw in text.split('\n') {
            let mut cur = String::new();
            for word in raw.split_whitespace() {
                let candidate = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
                let (w, _) = self.measure(g, &candidate, Family::Ui, size_px, bold, None);
                if w > max_width && !cur.is_empty() {
                    lines.push(std::mem::take(&mut cur));
                    cur = word.to_string();
                } else {
                    cur = candidate;
                }
            }
            lines.push(cur);
        }
        lines
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        for (_, font) in self.fonts.drain() {
            unsafe {
                GdipDeleteFont(font);
            }
        }
        for (_, (family, _)) in self.families.drain() {
            unsafe {
                GdipDeleteFontFamily(family);
            }
        }
        self.buffer = None;
        if self.started {
            unsafe {
                GdiplusShutdown(self.token);
            }
        }
    }
}
