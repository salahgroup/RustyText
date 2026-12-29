//! Coloured glyphs: layered vectors (COLR), bitmaps (CBDT, sbix) and SVG documents.

mod bitmap;
mod painter;

use crate::cache::FaceData;
use crate::canvas::{Bitmap, BitmapData, Canvas};
use crate::glyph::Shape;
use rt_core::Color;
use skrifa::{GlyphId, MetadataProvider};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

/// Largest side of a coloured glyph, in pixels.
const MAX_SIDE: f32 = 1024.0;

/// The glyph as a picture, or `None` when the font does not colour it.
pub(crate) fn render(face: &FaceData, glyph: u16, shape: &Shape, color: Color, offset: (f32, f32)) -> Option<Bitmap> {
    let font = face.font()?;
    let id = GlyphId::new(u32::from(glyph));
    if let Some(colored) = font.color_glyphs().get(id) {
        return painter::render(face, &font, &colored, id, shape, color, offset);
    }
    bitmap::svg(&font, glyph, shape, offset).or_else(|| bitmap::strike(&font, id, shape, offset))
}

/// Paints a coloured glyph through any transform, `transform` being relative to its pen.
pub(crate) fn draw(canvas: &mut Canvas, bitmap: &Bitmap, transform: Transform, alpha: u8) {
    let BitmapData::Color(data) = &bitmap.data else { return };
    let Some(source) = tiny_skia::PixmapRef::from_bytes(data, bitmap.width, bitmap.height) else { return };
    let paint = PixmapPaint { opacity: f32::from(alpha) / 255.0, quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
    let (mut pixmap, mask) = canvas.parts();
    pixmap.draw_pixmap(0, 0, source, &paint, transform.pre_translate(bitmap.left as f32, bitmap.top as f32), mask);
}

/// A transparent picture covering the box, given in pixels around the pen.
fn surface(left: f32, top: f32, right: f32, bottom: f32) -> Option<(Pixmap, i32, i32)> {
    let (x, y) = (left.floor(), top.floor());
    let (w, h) = ((right.ceil() - x), (bottom.ceil() - y));
    if !(w >= 1.0 && h >= 1.0 && w <= MAX_SIDE && h <= MAX_SIDE) {
        return None;
    }
    Some((Pixmap::new(w as u32, h as u32)?, x as i32, y as i32))
}

fn finish(pixmap: Pixmap, left: i32, top: i32) -> Bitmap {
    Bitmap { left, top, width: pixmap.width(), height: pixmap.height(), data: BitmapData::Color(pixmap.take()) }
}
