//! Tiny anti-aliased 2D canvas built on an RGB buffer plus an outline font.

use ab_glyph::{point, Font, FontVec, Glyph, PxScale, ScaleFont};
use anyhow::{Context, Result};
use image::RgbImage;

pub type Color = [u8; 3];

pub const WHITE: Color = [235, 242, 250];
pub const MUTED: Color = [122, 141, 163];
pub const DIM: Color = [74, 90, 110];

pub fn hex(s: &str) -> Color {
    let s = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).unwrap_or(0xFFFFFF);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

pub fn to_hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

pub struct Fonts {
    pub bold: FontVec,
    pub regular: FontVec,
    pub mono: FontVec,
    pub serif: FontVec,
}

impl Fonts {
    pub fn load() -> Result<Self> {
        let candidates_bold = [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        ];
        let candidates_regular = [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        ];
        let read = |list: &[&str]| -> Result<Vec<u8>> {
            for p in list {
                if let Ok(data) = std::fs::read(p) {
                    return Ok(data);
                }
            }
            anyhow::bail!("не найден TTF-шрифт (проверьте пакет fonts-dejavu-core)")
        };
        let mono = [
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        ];
        let serif = [
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf",
        ];
        let bold = FontVec::try_from_vec(read(&candidates_bold)?).context("bad bold font")?;
        let regular = FontVec::try_from_vec(read(&candidates_regular)?).context("bad font")?;
        let mono = FontVec::try_from_vec(read(&mono)?).context("bad mono font")?;
        let serif = FontVec::try_from_vec(read(&serif)?).context("bad serif font")?;
        Ok(Self {
            bold,
            regular,
            mono,
            serif,
        })
    }
}

pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    /// Multiplier applied to every text size, so a skin can scale all of its
    /// typography at once.
    pub text_scale: f32,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0; (width * height * 3) as usize],
            text_scale: 1.0,
        }
    }

    pub fn with_text_scale(width: u32, height: u32, text_scale: f32) -> Self {
        let mut c = Self::new(width, height);
        c.text_scale = text_scale;
        c
    }

    #[inline]
    pub fn put(&mut self, x: i32, y: i32, color: Color, alpha: f32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 || alpha <= 0.0 {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let i = ((y as u32 * self.width + x as u32) * 3) as usize;
        for c in 0..3 {
            let dst = self.data[i + c] as f32;
            let src = color[c] as f32;
            self.data[i + c] = (dst + (src - dst) * a).round().clamp(0.0, 255.0) as u8;
        }
    }

    /// Radial background: `inner` in the middle, `outer` at `radius` and beyond.
    pub fn radial_gradient(&mut self, cx: f32, cy: f32, radius: f32, inner: Color, outer: Color) {
        for y in 0..self.height {
            for x in 0..self.width {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let t = ((dx * dx + dy * dy).sqrt() / radius).clamp(0.0, 1.0);
                let c = mix(inner, outer, t);
                let i = ((y * self.width + x) * 3) as usize;
                self.data[i..i + 3].copy_from_slice(&c);
            }
        }
    }

    #[allow(dead_code)]
    pub fn vertical_gradient(&mut self, top: Color, bottom: Color) {
        for y in 0..self.height {
            let t = y as f32 / (self.height.max(2) - 1) as f32;
            let c = mix(top, bottom, t);
            for x in 0..self.width {
                let i = ((y * self.width + x) * 3) as usize;
                self.data[i..i + 3].copy_from_slice(&c);
            }
        }
    }

    pub fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color, alpha: f32) {
        for y in y0.max(0)..y1.min(self.height as i32) {
            for x in x0.max(0)..x1.min(self.width as i32) {
                self.put(x, y, color, alpha);
            }
        }
    }

    /// Rounded rectangle with a signed-distance based 1px anti-aliased border.
    #[allow(clippy::too_many_arguments)]
    #[allow(dead_code)]
    pub fn round_rect(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        radius: f32,
        color: Color,
        alpha: f32,
    ) {
        let r = radius.min((x1 - x0).abs() / 2.0).min((y1 - y0).abs() / 2.0);
        let ys = y0.floor().max(0.0) as i32;
        let ye = (y1.ceil() as i32).min(self.height as i32);
        let xs = x0.floor().max(0.0) as i32;
        let xe = (x1.ceil() as i32).min(self.width as i32);
        for y in ys..ye {
            for x in xs..xe {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let dx = ((x0 + r) - px).max(px - (x1 - r)).max(0.0);
                let dy = ((y0 + r) - py).max(py - (y1 - r)).max(0.0);
                let dist = (dx * dx + dy * dy).sqrt() - r;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                self.put(x, y, color, cov * alpha);
            }
        }
    }

    /// Filled anti-aliased circle.
    pub fn disc(&mut self, cx: f32, cy: f32, radius: f32, color: Color, alpha: f32) {
        let ys = (cy - radius - 1.0).floor().max(0.0) as i32;
        let ye = ((cy + radius + 1.0).ceil() as i32).min(self.height as i32);
        let xs = (cx - radius - 1.0).floor().max(0.0) as i32;
        let xe = ((cx + radius + 1.0).ceil() as i32).min(self.width as i32);
        for y in ys..ye {
            for x in xs..xe {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let dist = (dx * dx + dy * dy).sqrt();
                let cov = (radius + 0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.put(x, y, color, cov * alpha);
                }
            }
        }
    }

    /// Anti-aliased ring segment. Angles are in degrees, 0 = top, clockwise.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        thickness: f32,
        start_deg: f32,
        end_deg: f32,
        color: Color,
        alpha: f32,
    ) {
        let outer = radius + thickness / 2.0;
        let ys = (cy - outer - 1.0).floor().max(0.0) as i32;
        let ye = ((cy + outer + 1.0).ceil() as i32).min(self.height as i32);
        let xs = (cx - outer - 1.0).floor().max(0.0) as i32;
        let xe = ((cx + outer + 1.0).ceil() as i32).min(self.width as i32);
        let span = (end_deg - start_deg).rem_euclid(360.0);
        let aa_angle = (1.0 / radius.max(1.0)).to_degrees() * 1.2;

        for y in ys..ye {
            for x in xs..xe {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let dx = px - cx;
                let dy = py - cy;
                let dist = (dx * dx + dy * dy).sqrt();
                let cov_radial = (thickness / 2.0 + 0.5 - (dist - radius).abs()).clamp(0.0, 1.0);
                if cov_radial <= 0.0 {
                    continue;
                }
                let mut ang = dx.atan2(-dy).to_degrees();
                if ang < 0.0 {
                    ang += 360.0;
                }
                let rel = (ang - start_deg).rem_euclid(360.0);
                let cov_ang = if span >= 359.9 {
                    1.0
                } else if rel <= span {
                    (rel + aa_angle).min(span - rel + aa_angle).min(1.0)
                } else {
                    0.0
                };
                let cov = cov_radial * cov_ang;
                if cov > 0.0 {
                    self.put(x, y, color, cov * alpha);
                }
            }
        }
    }

    /// Thick anti-aliased line segment.
    #[allow(clippy::too_many_arguments)]
    pub fn line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        width: f32,
        color: Color,
        alpha: f32,
    ) {
        let steps = ((x1 - x0).abs().max((y1 - y0).abs()) / 0.5).max(1.0) as i32;
        let r = width / 2.0;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let cx = x0 + (x1 - x0) * t;
            let cy = y0 + (y1 - y0) * t;
            for oy in (cy - r - 1.0) as i32..=(cy + r + 1.0) as i32 {
                for ox in (cx - r - 1.0) as i32..=(cx + r + 1.0) as i32 {
                    let d =
                        ((ox as f32 + 0.5 - cx).powi(2) + (oy as f32 + 0.5 - cy).powi(2)).sqrt();
                    let cov = (r + 0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.put(ox, oy, color, cov * alpha);
                    }
                }
            }
        }
    }

    pub fn blit(&mut self, img: &image::RgbImage, x: i32, y: i32, alpha: f32) {
        for (ix, iy, px) in img.enumerate_pixels() {
            let [r, g, b] = px.0;
            self.put(x + ix as i32, y + iy as i32, [r, g, b], alpha);
        }
    }

    pub fn into_image(self) -> RgbImage {
        RgbImage::from_raw(self.width, self.height, self.data)
            .expect("canvas buffer has the right size")
    }

    // ------------------------------------------------------------------ text

    pub fn text_width(&self, font: &FontVec, size: f32, text: &str) -> f32 {
        let scaled = font.as_scaled(PxScale::from(size * self.text_scale));
        let mut w = 0.0;
        let mut prev = None;
        for ch in text.chars() {
            let id = font.glyph_id(ch);
            if let Some(p) = prev {
                w += scaled.kern(p, id);
            }
            w += scaled.h_advance(id);
            prev = Some(id);
        }
        w
    }

    /// Draw a single line of text with an optional drop shadow.
    /// `x`,`y` are the top-left corner of the line box (not the baseline).
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        font: &FontVec,
        size: f32,
        text: &str,
        x: f32,
        y: f32,
        color: Color,
        align: Align,
    ) -> f32 {
        let size = size * self.text_scale;
        let width = self.text_width(font, size, text);
        let start_x = match align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        let scaled = font.as_scaled(PxScale::from(size));
        let baseline = y + scaled.ascent();
        let mut pen = start_x;
        let mut prev = None;
        for ch in text.chars() {
            let id = font.glyph_id(ch);
            if let Some(p) = prev {
                pen += scaled.kern(p, id);
            }
            let glyph: Glyph =
                id.with_scale_and_position(PxScale::from(size), point(pen, baseline));
            if let Some(outline) = font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, cov| {
                    let px = bounds.min.x + gx as f32;
                    let py = bounds.min.y + gy as f32;
                    self.put(px as i32, py as i32, color, cov);
                });
            }
            pen += scaled.h_advance(id);
            prev = Some(id);
        }
        width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        for s in ["#35C8FF", "#000000", "#FFFFFF", "#4be3b0"] {
            assert_eq!(to_hex(hex(s)).to_ascii_uppercase(), s.to_ascii_uppercase());
        }
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}
