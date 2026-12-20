//! Small software renderer used by the Linux (X11) user interface.
//!
//! Pure Rust: an ARGB framebuffer with alpha-blended rectangles, anti-aliased rounded rectangles
//! and circles (signed-distance coverage), and text rendered with embedded DejaVu Sans fonts via
//! the `fontdue` rasterizer. It contains no platform calls, so its unit tests also run on a
//! Windows build host.

use std::sync::OnceLock;

use fontdue::{Font, FontSettings};

pub const FONT_REGULAR_BYTES: &[u8] = include_bytes!("../../assets/fonts/DejaVuSans.ttf");
pub const FONT_BOLD_BYTES: &[u8] = include_bytes!("../../assets/fonts/DejaVuSans-Bold.ttf");

struct Fonts {
    regular: Font,
    bold: Font,
}

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let regular = Font::from_bytes(FONT_REGULAR_BYTES, FontSettings::default())
            .expect("embedded DejaVuSans.ttf must parse");
        let bold = Font::from_bytes(FONT_BOLD_BYTES, FontSettings::default())
            .expect("embedded DejaVuSans-Bold.ttf must parse");
        Fonts { regular, bold }
    })
}

#[inline]
fn font_for(bold: bool) -> &'static Font {
    if bold {
        &fonts().bold
    } else {
        &fonts().regular
    }
}

/// Framebuffer of 0x00RRGGBB pixels (row-major, top-left origin).
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u32>,
}

#[inline]
fn lerp_channel(dst: u32, src: u32, a: u32) -> u32 {
    // a is 0..=255 coverage * alpha
    let inv = 255 - a;
    ((dst * inv + src * a + 127) / 255) & 0xFF
}

#[inline]
fn blend_rgb(dst: u32, src: u32, a: u32) -> u32 {
    if a == 0 {
        return dst;
    }
    if a >= 255 {
        return src & 0x00FF_FFFF;
    }
    let r = lerp_channel((dst >> 16) & 0xFF, (src >> 16) & 0xFF, a);
    let g = lerp_channel((dst >> 8) & 0xFF, (src >> 8) & 0xFF, a);
    let b = lerp_channel(dst & 0xFF, src & 0xFF, a);
    (r << 16) | (g << 8) | b
}

#[inline]
fn coverage(d: f32) -> u32 {
    // Signed distance d (negative inside); one-pixel anti-aliased edge.
    let c = (0.5 - d).clamp(0.0, 1.0);
    (c * 255.0 + 0.5) as u32
}

#[inline]
fn rounded_box_coverage(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    let outside = (ax * ax + ay * ay).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

impl Canvas {
    pub fn new(w: usize, h: usize, bg: u32) -> Self {
        Self { w, h, pixels: vec![bg & 0x00FF_FFFF; w * h] }
    }

    pub fn clear(&mut self, color: u32) {
        self.pixels.fill(color & 0x00FF_FFFF);
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: u32, alpha: u8) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || alpha == 0 {
            return;
        }
        let idx = y as usize * self.w + x as usize;
        self.pixels[idx] = blend_rgb(self.pixels[idx], color, alpha as u32);
    }

    #[inline]
    fn blend_coverage(&mut self, x: i32, y: i32, color: u32, cov: f32, alpha: f32) {
        let a = (cov * alpha).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        self.blend_pixel(x, y, color, (a * 255.0 + 0.5) as u8);
    }

    /// Axis-aligned rectangle (clipped to the canvas).
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w as i32);
        let y1 = (y + h).min(self.h as i32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let c = color & 0x00FF_FFFF;
        for yy in y0..y1 {
            let row = yy as usize * self.w;
            for xx in x0..x1 {
                self.pixels[row + xx as usize] = c;
            }
        }
    }

    /// Alpha-blended rectangle (alpha 0..=255).
    pub fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32, alpha: u8) {
        if alpha == 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w as i32);
        let y1 = (y + h).min(self.h as i32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.blend_pixel(xx, yy, color, alpha);
            }
        }
    }

    /// Anti-aliased rounded rectangle fill.
    pub fn fill_rounded_rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: f32, color: u32) {
        self.fill_rounded_rect_alpha(x, y, w, h, radius, color, 255);
    }

    pub fn fill_rounded_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, radius: f32, color: u32, alpha: u8) {
        if w <= 0 || h <= 0 || alpha == 0 {
            return;
        }
        let r = radius.max(0.0).min(w as f32 / 2.0).min(h as f32 / 2.0);
        let cx = x as f32 + w as f32 / 2.0;
        let cy = y as f32 + h as f32 / 2.0;
        let hx = w as f32 / 2.0;
        let hy = h as f32 / 2.0;
        let ya = (y - 1).max(0);
        let yb = (y + h + 1).min(self.h as i32);
        let xa = (x - 1).max(0);
        let xb = (x + w + 1).min(self.w as i32);
        let fa = alpha as f32 / 255.0;
        for yy in ya..yb {
            for xx in xa..xb {
                let px = xx as f32 + 0.5;
                let py = yy as f32 + 0.5;
                let d = rounded_box_coverage(px, py, cx, cy, hx, hy, r);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_coverage(xx, yy, color, cov, fa);
                }
            }
        }
    }

    /// Anti-aliased rounded-rectangle outline of the given stroke thickness (centered on the
    /// rectangle edge).
    pub fn stroke_rounded_rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: f32, thickness: f32, color: u32) {
        if w <= 0 || h <= 0 || thickness <= 0.0 {
            return;
        }
        let r = radius.max(0.0).min(w as f32 / 2.0).min(h as f32 / 2.0);
        let cx = x as f32 + w as f32 / 2.0;
        let cy = y as f32 + h as f32 / 2.0;
        let hx = w as f32 / 2.0;
        let hy = h as f32 / 2.0;
        let half_t = thickness / 2.0;
        let pad = (half_t + 1.0).ceil() as i32;
        let ya = (y - pad).max(0);
        let yb = (y + h + pad).min(self.h as i32);
        let xa = (x - pad).max(0);
        let xb = (x + w + pad).min(self.w as i32);
        for yy in ya..yb {
            for xx in xa..xb {
                let px = xx as f32 + 0.5;
                let py = yy as f32 + 0.5;
                let d = rounded_box_coverage(px, py, cx, cy, hx, hy, r);
                let edge = d.abs() - half_t;
                let cov = (0.5 - edge).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_coverage(xx, yy, color, cov, 1.0);
                }
            }
        }
    }

    /// Anti-aliased filled circle.
    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: u32) {
        if r <= 0.0 {
            return;
        }
        let ya = (cy - r - 1.0).floor() as i32;
        let yb = (cy + r + 1.0).ceil() as i32;
        let xa = (cx - r - 1.0).floor() as i32;
        let xb = (cx + r + 1.0).ceil() as i32;
        for yy in ya.max(0)..yb.min(self.h as i32) {
            for xx in xa.max(0)..xb.min(self.w as i32) {
                let dx = xx as f32 + 0.5 - cx;
                let dy = yy as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt() - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_coverage(xx, yy, color, cov, 1.0);
                }
            }
        }
    }

    /// Anti-aliased circle outline.
    pub fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, color: u32) {
        if r <= 0.0 || thickness <= 0.0 {
            return;
        }
        let half_t = thickness / 2.0;
        let ya = (cy - r - half_t - 1.0).floor() as i32;
        let yb = (cy + r + half_t + 1.0).ceil() as i32;
        let xa = (cx - r - half_t - 1.0).floor() as i32;
        let xb = (cx + r + half_t + 1.0).ceil() as i32;
        for yy in ya.max(0)..yb.min(self.h as i32) {
            for xx in xa.max(0)..xb.min(self.w as i32) {
                let dx = xx as f32 + 0.5 - cx;
                let dy = yy as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt() - r;
                let cov = (0.5 - (d.abs() - half_t)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_coverage(xx, yy, color, cov, 1.0);
                }
            }
        }
    }

    /// Width of `text` in pixels at `px` size (no kerning; matches `draw_text` advances).
    pub fn text_width(&self, text: &str, px: f32, bold: bool) -> f32 {
        let font = font_for(bold);
        let mut width = 0.0f32;
        for ch in text.chars() {
            width += font.metrics(ch, px).advance_width;
        }
        width
    }

    /// Draw `text` with its baseline at `baseline_y` and left edge at `x`. Returns the advance
    /// width. Glyphs outside the canvas are clipped.
    pub fn draw_text(&mut self, x: f32, baseline_y: f32, text: &str, px: f32, bold: bool, color: u32) -> f32 {
        let font = font_for(bold);
        let mut pen = x;
        for ch in text.chars() {
            if ch.is_control() {
                continue;
            }
            let (m, bitmap) = font.rasterize(ch, px);
            let gx = pen.round() as i32 + m.xmin;
            let gy = baseline_y.round() as i32 - (m.ymin + m.height as i32);
            if m.width > 0 && m.height > 0 {
                for row in 0..m.height {
                    let py = gy + row as i32;
                    if py < 0 || py as usize >= self.h {
                        continue;
                    }
                    for col in 0..m.width {
                        let cov = bitmap[row * m.width + col];
                        if cov != 0 {
                            self.blend_pixel(gx + col as i32, py, color, cov);
                        }
                    }
                }
            }
            pen += m.advance_width;
        }
        pen - x
    }

    /// Draw text clipped to `max_width`; appends "..." when the text is wider. Returns the width
    /// actually drawn.
    pub fn draw_text_clipped(&mut self, x: f32, baseline_y: f32, max_width: f32, text: &str, px: f32, bold: bool, color: u32) -> f32 {
        let full = self.text_width(text, px, bold);
        if full <= max_width {
            return self.draw_text(x, baseline_y, text, px, bold, color);
        }
        let ell = "...";
        let ell_w = self.text_width(ell, px, bold);
        if ell_w >= max_width {
            return 0.0;
        }
        let mut out = String::new();
        let mut w = 0.0f32;
        for ch in text.chars() {
            let cw = font_for(bold).metrics(ch, px).advance_width;
            if w + cw + ell_w > max_width {
                break;
            }
            out.push(ch);
            w += cw;
        }
        // Trim trailing whitespace before the ellipsis.
        while out.ends_with(' ') {
            out.pop();
        }
        let shown = format!("{out}{ell}");
        self.draw_text(x, baseline_y, &shown, px, bold, color)
    }

    /// Draw centered text inside the horizontal span [cx - max_w/2, cx + max_w/2] using the
    /// glyph-box vertical center of `px` size at `center_y`. Returns the drawn width.
    pub fn draw_text_centered(&mut self, cx: f32, center_y: f32, max_width: f32, text: &str, px: f32, bold: bool, color: u32) -> f32 {
        let baseline = center_y + px * 0.36;
        let full = self.text_width(text, px, bold);
        let w = full.min(max_width);
        self.draw_text_clipped(cx - w / 2.0, baseline, max_width, text, px, bold, color)
    }

    /// Draw left-aligned text with its glyph-box vertically centered on `center_y`.
    pub fn draw_text_vcenter(&mut self, x: f32, center_y: f32, text: &str, px: f32, bold: bool, color: u32) -> f32 {
        self.draw_text(x, center_y + px * 0.36, text, px, bold, color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_fonts_parse_and_rasterize_text() {
        let mut c = Canvas::new(240, 60, 0x0F1116);
        let w = c.draw_text(8.0, 40.0, "Clackwave 1.0", 20.0, true, 0xF3F5FA);
        assert!(w > 60.0, "advance too small: {w}");
        let bright = c.pixels.iter().filter(|&&p| p != 0x0F1116).count();
        assert!(bright > 50, "expected rendered glyph pixels, got {bright}");
        // Outside the text span stays background.
        assert_eq!(c.pixels[0], 0x0F1116);
        assert!(c.text_width("Clackwave", 20.0, false) > 0.0);
    }

    #[test]
    fn rects_and_rounded_corners_blend() {
        let mut c = Canvas::new(64, 64, 0x000000);
        c.fill_rect(4, 4, 20, 10, 0xFF0000);
        assert_eq!(c.pixels[4 * 64 + 4], 0xFF0000);
        assert_eq!(c.pixels[14 * 64 + 4], 0x000000);
        c.fill_rounded_rect(20, 20, 40, 30, 10.0, 0x00FF00);
        // Center of the rounded rect is solid; the exact corner stays background.
        assert_eq!(c.pixels[35 * 64 + 40], 0x00FF00);
        assert_eq!(c.pixels[20 * 64 + 20], 0x000000);
        // Pixel (22, 23) straddles the corner arc (center 30,30 radius 10) and is anti-aliased
        // (neither background nor pure green).
        let edge = c.pixels[23 * 64 + 22];
        assert!(edge != 0x000000 && edge != 0x00FF00, "expected AA blend at corner, got {edge:#08x}");
    }

    #[test]
    fn clipped_text_respects_width_and_ellipsis() {
        let mut c = Canvas::new(300, 50, 0x000000);
        let full = c.text_width("Red Switch Mechanical Keyboard", 16.0, false);
        assert!(full > 150.0);
        let drawn = c.draw_text_clipped(5.0, 30.0, 120.0, "Red Switch Mechanical Keyboard", 16.0, false, 0xFFFFFF);
        assert!(drawn > 0.0 && drawn <= 121.0, "clipped width {drawn} exceeds max");
        // Text that fits is drawn unchanged.
        let small = c.draw_text_clipped(5.0, 45.0, 250.0, "Red", 16.0, false, 0xFFFFFF);
        let expected = c.text_width("Red", 16.0, false);
        assert!((small - expected).abs() < 0.01);
    }

    #[test]
    fn circle_and_stroke_do_not_panic_out_of_bounds() {
        let mut c = Canvas::new(40, 40, 0x101010);
        c.fill_circle(-5.0, -5.0, 10.0, 0xFFCC00);
        c.fill_circle(38.0, 38.0, 6.0, 0x00CCFF);
        c.stroke_circle(20.0, 20.0, 12.0, 2.0, 0xFFFFFF);
        c.stroke_rounded_rect(2, 2, 36, 36, 6.0, 1.0, 0x888888);
        c.fill_rounded_rect_alpha(5, 5, 10, 10, 3.0, 0xFFFFFF, 80);
        assert_eq!(c.pixels[20 * 40 + 20], 0x101010);
    }
}
