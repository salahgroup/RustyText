//! Glyph runs: cached bitmaps when upright, filled outlines when turned or huge.

use crate::cache::{FaceData, GlyphKey};
use crate::canvas::{Bitmap, Canvas};
use crate::glyph::{self, Shape};
use crate::items::Painter;
use crate::shape::paint;
use rt_scene::GlyphRun;
use std::sync::Arc;
use tiny_skia::{FillRule, Transform};

/// Above this size in pixels, a glyph is drawn each time rather than kept.
const MAX_CACHED_PPEM: f32 = 200.0;
const MAX_PPEM: f32 = 20_000.0;

impl Painter<'_> {
    pub fn glyphs(&mut self, canvas: &mut Canvas, run: &GlyphRun, to_page: Transform) {
        let ppem = self.px(run.size).min(MAX_PPEM);
        let stretch = run.scale as f32;
        if !(ppem > 0.05 && stretch > 0.0 && stretch <= 100.0) || run.color.a == 0 {
            return;
        }
        let Some((data, index)) = self.fonts.font(run.font) else { return };
        let (face_id, face) = self.cache.face(data, index, &run.variations);
        let origin = (run.origin.x.to_pt() * self.scale, run.origin.y.to_pt() * self.scale);
        let upright = to_page.is_identity();
        let shape = Shape { ppem, stretch, bold: run.fake_bold, italic: run.fake_italic };
        for g in run.glyphs.iter() {
            let x = origin.0 + g.x.to_pt() * self.scale;
            let y = origin.1 + g.y.to_pt() * self.scale;
            let (px, py) = (x as f32, y as f32);
            if outside(canvas, to_page, px, py, ppem * stretch.max(1.0)) {
                continue;
            }
            if upright && ppem * stretch.max(1.0) <= MAX_CACHED_PPEM {
                // Positions are rounded to a quarter of a pixel, before the offset of the region.
                let (qx, qy) = ((x * 4.0).round() as i64, (y * 4.0).round() as i64);
                let key = GlyphKey {
                    face: face_id,
                    glyph: g.id,
                    size: ppem.to_bits(),
                    stretch: stretch.to_bits(),
                    bold: run.fake_bold,
                    italic: run.fake_italic,
                    subpixel: (qx.rem_euclid(4) as u8, qy.rem_euclid(4) as u8),
                    color: 0,
                };
                if let Some(bitmap) = self.bitmap(key, &face, &shape, run) {
                    canvas.blit(&bitmap, qx.div_euclid(4) as i32, qy.div_euclid(4) as i32, run.color);
                }
            } else {
                self.draw_turned(canvas, &face, g.id, &shape, run, (px, py), to_page);
            }
        }
    }

    fn bitmap(&mut self, mut key: GlyphKey, face: &FaceData, shape: &Shape, run: &GlyphRun) -> Option<Arc<Bitmap>> {
        if let Some(found) = self.cache.glyphs.get(&key) {
            return found.clone();
        }
        // Coloured glyphs depend on the text colour, so are filed under it.
        let color = run.color;
        let colored_key = GlyphKey { color: u32::from_le_bytes([color.r, color.g, color.b, 1]), ..key };
        if let Some(found) = self.cache.glyphs.get(&colored_key) {
            return found.clone();
        }
        let offset = (f32::from(key.subpixel.0) / 4.0, f32::from(key.subpixel.1) / 4.0);
        let made = match crate::colr::render(face, key.glyph, shape, color, offset) {
            Some(bitmap) => {
                key = colored_key;
                Some(bitmap)
            }
            None => glyph::coverage(face, key.glyph, shape, offset),
        }
        .map(Arc::new);
        self.cache.keep_glyph(key, made.clone());
        made
    }

    /// Without the cache: the outline, or the coloured bitmap, goes through the transform.
    #[allow(clippy::too_many_arguments)]
    fn draw_turned(
        &mut self,
        canvas: &mut Canvas,
        face: &FaceData,
        id: u16,
        shape: &Shape,
        run: &GlyphRun,
        at: (f32, f32),
        to_page: Transform,
    ) {
        let transform = canvas.local(to_page).pre_translate(at.0, at.1);
        // Coloured glyphs are pictures: render them at a bounded size, then stretch.
        let small = Shape { ppem: shape.ppem.min(MAX_CACHED_PPEM * 2.0), ..*shape };
        if let Some(bitmap) = crate::colr::render(face, id, &small, run.color, (0.0, 0.0)) {
            crate::colr::draw(canvas, &bitmap, transform.pre_scale(shape.ppem / small.ppem, shape.ppem / small.ppem), run.color.a);
            return;
        }
        let Some(path) = glyph::path(face, id, shape) else { return };
        let (mut pixmap, mask) = canvas.parts();
        let paint = paint(run.color);
        pixmap.fill_path(&path, &paint, FillRule::Winding, transform, mask);
        if shape.bold {
            let stroke = tiny_skia::Stroke { width: shape.ppem * crate::BOLD_STROKE, ..Default::default() };
            pixmap.stroke_path(&path, &paint, &stroke, transform, mask);
        }
    }
}

/// True when a glyph of this size at this pen position cannot touch the canvas.
fn outside(canvas: &Canvas, to_page: Transform, x: f32, y: f32, size: f32) -> bool {
    let mut p = tiny_skia::Point::from_xy(x, y);
    canvas.local(to_page).map_point(&mut p);
    let reach = size * 3.0 + 2.0;
    p.x < -reach || p.y < -reach || p.x > canvas.pixmap.width() as f32 + reach || p.y > canvas.pixmap.height() as f32 + reach
}
