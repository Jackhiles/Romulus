//! Drawing: rectangles, rounded rectangles, text and images through SDL2's renderer
//! (the GPU on the Vita). Glyphs are rasterised with fontdue and kept as textures.

use sdl2::pixels::{Color, PixelFormatEnum};
use sdl2::rect::Rect;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::collections::HashMap;

pub const W: i32 = 960;
pub const H: i32 = 544;

const REGULAR: &[u8] = include_bytes!("../assets/fonts/Nunito-400.ttf");
const BOLD: &[u8] = include_bytes!("../assets/fonts/Nunito-800.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Bold,
}

struct Glyph {
    tex: Option<Texture>,
    w: u32,
    h: u32,
    xmin: i32,
    /// Distance from the baseline to the bitmap's top.
    top: i32,
    advance: f32,
}

/// A texture of decoded image data, e.g. a cover.
pub struct Image {
    pub tex: Texture,
    pub w: u32,
    pub h: u32,
}

pub struct Gfx {
    pub canvas: Canvas<Window>,
    tc: TextureCreator<WindowContext>,
    fonts: [fontdue::Font; 2],
    glyphs: HashMap<(Weight, u16, char), Glyph>,
    /// Quarter-circle masks by radius, for rounded corners.
    corners: HashMap<u16, Texture>,
}

pub fn rgb(hex: u32) -> Color {
    Color::RGB((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn rgba(hex: u32, a: u8) -> Color {
    Color::RGBA((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, a)
}

impl Gfx {
    pub fn new(canvas: Canvas<Window>) -> Result<Self, String> {
        let tc = canvas.texture_creator();
        let load = |b: &[u8]| {
            fontdue::Font::from_bytes(b, fontdue::FontSettings::default())
                .map_err(|e| e.to_string())
        };
        let mut canvas = canvas;
        canvas.set_blend_mode(BlendMode::Blend);
        Ok(Self {
            canvas,
            tc,
            fonts: [load(REGULAR)?, load(BOLD)?],
            glyphs: HashMap::new(),
            corners: HashMap::new(),
        })
    }

    pub fn clear(&mut self, c: Color) {
        self.canvas.set_draw_color(c);
        self.canvas.clear();
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.canvas.set_draw_color(c);
        let _ = self.canvas.fill_rect(Rect::new(x, y, w as u32, h as u32));
    }

    /// Make the corner mask for radius `r` if it isn't there yet.
    fn ensure_corner(&mut self, r: u16) {
        if !self.corners.contains_key(&r) {
            let size = r as u32;
            let mut px = vec![0u8; (size * size * 4) as usize];
            // Quarter circle centred on the bottom-right pixel corner (the top-left
            // corner of a rectangle); other corners flip it.
            for y in 0..size {
                for x in 0..size {
                    let dx = size as f32 - (x as f32 + 0.5);
                    let dy = size as f32 - (y as f32 + 0.5);
                    let d = (dx * dx + dy * dy).sqrt();
                    let a = (r as f32 - d + 0.5).clamp(0.0, 1.0);
                    let i = ((y * size + x) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
                }
            }
            let Ok(mut t) = self
                .tc
                .create_texture_static(PixelFormatEnum::ABGR8888, size, size)
            else {
                return;
            };
            if t.update(None, &px, (size * 4) as usize).is_err() {
                return;
            }
            t.set_blend_mode(BlendMode::Blend);
            self.corners.insert(r, t);
        }
    }

    /// A filled rectangle with rounded corners.
    pub fn rrect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: Color) {
        let r = r.min(w / 2).min(h / 2).max(0);
        if r == 0 {
            return self.rect(x, y, w, h, c);
        }
        self.rect(x + r, y, w - 2 * r, h, c);
        self.rect(x, y + r, r, h - 2 * r, c);
        self.rect(x + w - r, y + r, r, h - 2 * r, c);
        self.ensure_corner(r as u16);
        let Some(t) = self.corners.get_mut(&(r as u16)) else {
            return;
        };
        t.set_color_mod(c.r, c.g, c.b);
        t.set_alpha_mod(c.a);
        let s = r as u32;
        // The bottom-right corner turns 180° rather than flipping both ways (sdl2 0.37
        // mishandles that flip combination).
        for (dx, dy, angle, fh, fv) in [
            (x, y, 0.0, false, false),
            (x + w - r, y, 0.0, true, false),
            (x, y + h - r, 0.0, false, true),
            (x + w - r, y + h - r, 180.0, false, false),
        ] {
            let _ = self
                .canvas
                .copy_ex(t, None, Rect::new(dx, dy, s, s), angle, None, fh, fv);
        }
    }

    /// An outline of a rounded rectangle, `t` pixels wide.
    #[allow(clippy::too_many_arguments)]
    pub fn rframe(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        r: i32,
        t: i32,
        c: Color,
        inner: Color,
    ) {
        self.rrect(x - t, y - t, w + 2 * t, h + 2 * t, r + t, c);
        self.rrect(x, y, w, h, r, inner);
    }

    fn glyph(&mut self, weight: Weight, px: u16, ch: char) -> &Glyph {
        let key = (weight, px, ch);
        if !self.glyphs.contains_key(&key) {
            let font = &self.fonts[weight as usize];
            let (m, bitmap) = font.rasterize(ch, px as f32);
            let tex = if m.width > 0 && m.height > 0 {
                let mut data = Vec::with_capacity(bitmap.len() * 4);
                for a in bitmap {
                    data.extend_from_slice(&[255, 255, 255, a]);
                }
                self.tc
                    .create_texture_static(
                        PixelFormatEnum::ABGR8888,
                        m.width as u32,
                        m.height as u32,
                    )
                    .ok()
                    .and_then(|mut t| {
                        t.update(None, &data, m.width * 4).ok()?;
                        t.set_blend_mode(BlendMode::Blend);
                        Some(t)
                    })
            } else {
                None
            };
            self.glyphs.insert(
                key,
                Glyph {
                    tex,
                    w: m.width as u32,
                    h: m.height as u32,
                    xmin: m.xmin,
                    top: m.ymin + m.height as i32,
                    advance: m.advance_width,
                },
            );
        }
        &self.glyphs[&key]
    }

    /// Width of `s` in pixels.
    pub fn measure(&mut self, s: &str, px: u16, weight: Weight) -> i32 {
        let mut w = 0.0;
        for ch in s.chars() {
            w += self.glyph(weight, px, ch).advance;
        }
        w.ceil() as i32
    }

    /// Draw `s` with its top at `y` (the line box is about 1.3 × `px` tall). Returns the
    /// width drawn.
    pub fn text(&mut self, s: &str, x: i32, y: i32, px: u16, weight: Weight, c: Color) -> i32 {
        let baseline = y + (px as f32 * 1.02) as i32;
        let mut pen = x as f32;
        for ch in s.chars() {
            self.glyph(weight, px, ch);
            let Some(g) = self.glyphs.get_mut(&(weight, px, ch)) else {
                continue;
            };
            if let Some(t) = g.tex.as_mut() {
                t.set_color_mod(c.r, c.g, c.b);
                t.set_alpha_mod(c.a);
                let _ = self.canvas.copy(
                    t,
                    None,
                    Rect::new(pen.round() as i32 + g.xmin, baseline - g.top, g.w, g.h),
                );
            }
            pen += g.advance;
        }
        (pen - x as f32).ceil() as i32
    }

    /// `s` shortened with "…" to fit `max` pixels.
    pub fn fit(&mut self, s: &str, px: u16, weight: Weight, max: i32) -> String {
        if self.measure(s, px, weight) <= max {
            return s.to_string();
        }
        let ell = self.measure("…", px, weight);
        let mut out = String::new();
        let mut w = 0.0;
        for ch in s.chars() {
            let a = self.glyph(weight, px, ch).advance;
            if (w + a).ceil() as i32 + ell > max {
                break;
            }
            w += a;
            out.push(ch);
        }
        format!("{}…", out.trim_end())
    }

    /// Text clipped to `max` pixels wide with an ellipsis.
    #[allow(clippy::too_many_arguments)]
    pub fn text_fit(
        &mut self,
        s: &str,
        x: i32,
        y: i32,
        px: u16,
        weight: Weight,
        c: Color,
        max: i32,
    ) -> i32 {
        let s = self.fit(s, px, weight, max);
        self.text(&s, x, y, px, weight, c)
    }

    /// Centred text.
    pub fn text_center(&mut self, s: &str, cx: i32, y: i32, px: u16, weight: Weight, c: Color) {
        let w = self.measure(s, px, weight);
        self.text(s, cx - w / 2, y, px, weight, c);
    }

    /// Lines of `s` wrapped at `max` pixels (at most `lines`; the last gets "…").
    pub fn wrap(
        &mut self,
        s: &str,
        px: u16,
        weight: Weight,
        max: i32,
        lines: usize,
    ) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut cur = String::new();
        for word in s.split_whitespace() {
            let trial = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if self.measure(&trial, px, weight) <= max || cur.is_empty() {
                cur = trial;
            } else {
                out.push(std::mem::take(&mut cur));
                cur = word.to_string();
                if out.len() == lines {
                    break;
                }
            }
        }
        if !cur.is_empty() && out.len() < lines {
            out.push(cur);
        } else if out.len() == lines {
            let last = out.pop().unwrap_or_default();
            out.push(self.fit(&format!("{last} …"), px, weight, max));
        }
        out
    }

    pub fn image(&mut self, w: u32, h: u32, rgba: &[u8]) -> Option<Image> {
        let mut t = self
            .tc
            .create_texture_static(PixelFormatEnum::ABGR8888, w, h)
            .ok()?;
        t.update(None, rgba, (w * 4) as usize).ok()?;
        t.set_blend_mode(BlendMode::Blend);
        Some(Image { tex: t, w, h })
    }

    /// Draw `img` to fill the box, cropping the overflow (cover fit).
    pub fn draw_cover(&mut self, img: &mut Image, x: i32, y: i32, w: i32, h: i32, alpha: u8) {
        let (iw, ih) = (img.w as f32, img.h as f32);
        let scale = (w as f32 / iw).max(h as f32 / ih);
        let sw = (w as f32 / scale).min(iw);
        let sh = (h as f32 / scale).min(ih);
        let src = Rect::new(
            ((iw - sw) / 2.0) as i32,
            ((ih - sh) / 2.0) as i32,
            sw as u32,
            sh as u32,
        );
        img.tex.set_alpha_mod(alpha);
        let _ = self.canvas.copy(
            &img.tex,
            src,
            Rect::new(x, y, w.max(1) as u32, h.max(1) as u32),
        );
    }

    pub fn present(&mut self) {
        self.canvas.present();
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        // With unsafe_textures, textures are freed by hand. Each Image owns its texture
        // and the renderer outlives every Image.
        // SAFETY: `tex` is a valid handle not used again after this.
        unsafe { sdl2::sys::SDL_DestroyTexture(self.tex.raw()) };
    }
}
