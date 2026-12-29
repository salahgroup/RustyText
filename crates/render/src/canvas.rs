//! The pixels being painted: a window on the page, with the clip of the current group.

use crate::Image;
use rt_core::Color;
use std::sync::Arc;
use tiny_skia::{Mask, Pixmap, PixmapMut, Transform};

/// A small picture already rasterized, placed relative to a pen position.
pub(crate) struct Bitmap {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub data: BitmapData,
}

pub(crate) enum BitmapData {
    /// Alpha only, painted in the colour of the text.
    Coverage(Vec<u8>),
    /// Premultiplied RGBA, such as an emoji.
    Color(Vec<u8>),
}

pub(crate) struct Canvas {
    pub pixmap: Pixmap,
    /// Position of the first pixel in the full page.
    pub x: i32,
    pub y: i32,
    pub clip: Option<Arc<Mask>>,
    /// Painted over an opaque background, so that every pixel stays opaque.
    opaque: bool,
}

impl Canvas {
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Option<Self> {
        Some(Self { pixmap: Pixmap::new(width, height)?, x, y, clip: None, opaque: false })
    }

    pub fn clear(&mut self, color: Color) {
        self.pixmap.fill(skia_color(color));
        self.opaque = color.a == 255;
    }

    /// Turns a transform to page pixels into one to canvas pixels.
    pub fn local(&self, to_page: Transform) -> Transform {
        to_page.post_translate(-self.x as f32, -self.y as f32)
    }

    pub fn parts(&mut self) -> (PixmapMut<'_>, Option<&Mask>) {
        (self.pixmap.as_mut(), self.clip.as_deref())
    }

    /// Paints `bitmap` with its pen at the whole page pixel (`px`, `py`).
    pub fn blit(&mut self, bitmap: &Bitmap, px: i32, py: i32, color: Color) {
        let (cw, ch) = (i64::from(self.pixmap.width()), i64::from(self.pixmap.height()));
        let left = i64::from(px) + i64::from(bitmap.left) - i64::from(self.x);
        let top = i64::from(py) + i64::from(bitmap.top) - i64::from(self.y);
        let (w, h) = (i64::from(bitmap.width), i64::from(bitmap.height));
        let columns = (-left).max(0)..w.min(cw - left);
        if columns.is_empty() {
            return;
        }
        let mask = self.clip.as_deref().map(Mask::data);
        let pixels = self.pixmap.data_mut();
        let ink = u32::from_le_bytes([color.r, color.g, color.b, 255]);
        let alpha = u32::from(color.a);
        for row in (-top).max(0)..h.min(ch - top) {
            let source = (row * w + columns.start) as usize;
            let target = ((top + row) * cw + left + columns.start) as usize;
            let count = (columns.end - columns.start) as usize;
            let Some(dst) = pixels.get_mut(target * 4..(target + count) * 4) else { continue };
            let clip = mask.and_then(|m| m.get(target..target + count));
            let clip_at = |i: usize| clip.and_then(|c| c.get(i)).map_or(255, |&v| u32::from(v));
            match &bitmap.data {
                BitmapData::Coverage(data) => {
                    let Some(src) = data.get(source..source + count) else { continue };
                    for (i, (d, &coverage)) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src).enumerate() {
                        if coverage == 0 {
                            continue;
                        }
                        let a = match clip {
                            None if alpha == 255 => u32::from(coverage),
                            _ => div255(div255(u32::from(coverage) * alpha) * clip_at(i)),
                        };
                        *d = blend(u32::from_le_bytes(*d), ink, a).to_le_bytes();
                    }
                }
                BitmapData::Color(data) => {
                    let Some(src) = data.get(source * 4..(source + count) * 4) else { continue };
                    for (i, (d, s)) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0).enumerate() {
                        let factor = div255(alpha * clip_at(i));
                        let s = s.map(|v| div255(u32::from(v) * factor));
                        over(d, s, s[3]);
                    }
                }
            }
        }
    }

    pub fn into_image(self) -> Image {
        let (width, height) = (self.pixmap.width(), self.pixmap.height());
        let mut pixels = self.pixmap.take();
        for p in pixels.as_chunks_mut::<4>().0.iter_mut().take(if self.opaque { 0 } else { usize::MAX }) {
            if let [r, g, b, a @ 1..=254] = p {
                for c in [r, g, b] {
                    *c = ((u32::from(*c) * 255 + u32::from(*a) / 2) / u32::from(*a)).min(255) as u8;
                }
            }
        }
        Image { width, height, pixels }
    }
}

pub(crate) fn skia_color(c: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a)
}

fn div255(v: u32) -> u32 {
    (v + 127) / 255
}

/// Opaque `ink` laid over `dst` with coverage `a`, two channels at a time; exact division by 255.
fn blend(dst: u32, ink: u32, a: u32) -> u32 {
    const LANES: u32 = 0x00ff_00ff;
    let mix = |d: u32, s: u32| {
        let t = s * a + d * (255 - a) + 0x0080_0080;
        ((t + ((t >> 8) & LANES)) >> 8) & LANES
    };
    mix(dst & LANES, ink & LANES) | (mix((dst >> 8) & LANES, (ink >> 8) & LANES) << 8)
}

/// Source over destination, both premultiplied.
fn over(dst: &mut [u8], src: [u32; 4], alpha: u32) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d = (s + div255(u32::from(*d) * (255 - alpha))).min(255) as u8;
    }
}
