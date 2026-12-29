//! Places pictures on the page: cropping, opacity, smooth reduction, and the frame of a broken one.

use crate::canvas::Canvas;
use crate::items::Painter;
use crate::picture::Picture;
use crate::shape::paint;
use resvg::usvg;
use rt_core::{Color, Rect};
use rt_document::MediaId;
use rt_scene::Insets01;
use std::sync::Arc;
use tiny_skia::{FilterQuality, IntSize, Paint, PathBuilder, Pattern, Pixmap, SpreadMode, Transform};

/// Largest SVG raster kept; a bigger one is drawn straight from its vectors.
const MAX_SVG_RASTER: f32 = 6_000_000.0;
/// Inside and outline of the frame shown for a picture that cannot be read.
pub const BROKEN_FILL: Color = Color::rgb(0xe6, 0xe6, 0xe6);
/// Outline of that frame.
pub const BROKEN_EDGE: Color = Color::rgb(0x99, 0x99, 0x99);

/// Premultiplies in place: the straight pixels are not needed afterwards.
pub(crate) fn pixmap(mut data: Vec<u8>, width: u32, height: u32) -> Option<Pixmap> {
    for p in data.as_chunks_mut::<4>().0 {
        if let [r, g, b, a @ 0..=254] = p {
            for c in [r, g, b] {
                *c = ((u16::from(*c) * u16::from(*a) + 127) / 255) as u8;
            }
        }
    }
    Pixmap::from_vec(data, IntSize::from_wh(width, height)?)
}

/// Half the size, each pixel the mean of four.
pub(crate) fn halve(source: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (source.width() as usize, source.height() as usize);
    let mut out = Pixmap::new((w / 2).max(1) as u32, (h / 2).max(1) as u32)?;
    let width = out.width() as usize;
    let data = source.data();
    for (i, pixel) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % width * 2, i / width * 2);
        let at = |x: usize, y: usize, c: usize| u16::from(data.get((y.min(h - 1) * w + x.min(w - 1)) * 4 + c).copied().unwrap_or(0));
        for (c, v) in pixel.iter_mut().enumerate() {
            *v = ((at(x, y, c) + at(x + 1, y, c) + at(x, y + 1, c) + at(x + 1, y + 1, c) + 2) / 4) as u8;
        }
    }
    Some(out)
}

/// Where the whole picture would be for its visible part to fill `area`, as (x, y, width, height).
pub fn whole_picture(x: f32, y: f32, width: f32, height: f32, source: Insets01) -> Option<(f32, f32, f32, f32)> {
    let share = |a: f64, b: f64| (1.0 - a - b) as f32;
    let (sx, sy) = (share(source.left, source.right), share(source.top, source.bottom));
    if !(sx > 1e-4 && sy > 1e-4 && sx.is_finite() && sy.is_finite()) {
        return None;
    }
    let (w, h) = (width / sx, height / sy);
    Some((x - source.left as f32 * w, y - source.top as f32 * h, w, h))
}

/// What one picture covers on the page.
struct Placement {
    area: tiny_skia::Rect,
    whole: (f32, f32, f32, f32),
    opacity: f32,
}

impl Painter<'_> {
    pub fn image(&mut self, canvas: &mut Canvas, area: &Rect, id: &MediaId, source: Insets01, opacity: f64, to_page: Transform) {
        let Some(rect) = self.rect(area) else { return };
        let opacity = if opacity.is_finite() { opacity.clamp(0.0, 1.0) as f32 } else { 1.0 };
        let Some(whole) = whole_picture(rect.x(), rect.y(), rect.width(), rect.height(), source) else { return };
        let place = Placement { area: rect, whole, opacity };
        let Some(media) = self.media.get(id) else { return self.broken(canvas, rect, to_page) };
        let entry = self.cache.picture(id, media, self.fonts);
        // Device pixels per page pixel, along each side of the picture.
        let zoom = (to_page.sx.hypot(to_page.ky), to_page.kx.hypot(to_page.sy));
        let wanted = (whole.2 * zoom.0, whole.3 * zoom.1);
        match &mut entry.picture {
            Some(Picture::Raster(raster)) => {
                if entry.levels.is_empty() {
                    let Some(full) = pixmap(std::mem::take(&mut raster.rgba), raster.width, raster.height) else { return };
                    entry.levels.push(Arc::new(full));
                }
                // Bilinear filtering alone skips pixels below half size.
                let mut level = 0;
                loop {
                    let Some(last) = entry.levels.get(level).cloned() else { return };
                    let small = last.width() > 1 && last.height() > 1;
                    if !(small && wanted.0 < last.width() as f32 / 2.0 && wanted.1 < last.height() as f32 / 2.0) {
                        break draw_raster(canvas, &last, &place, to_page);
                    }
                    if entry.levels.len() == level + 1 {
                        let Some(next) = halve(&last) else { return };
                        entry.levels.push(Arc::new(next));
                    }
                    level += 1;
                }
            }
            Some(Picture::Svg(tree)) => {
                let tree = tree.clone();
                self.svg(canvas, &tree, &place, wanted, to_page);
            }
            None => self.broken(canvas, rect, to_page),
        }
    }

    fn svg(&mut self, canvas: &mut Canvas, tree: &Arc<usvg::Tree>, place: &Placement, wanted: (f32, f32), to_page: Transform) {
        let size = tree.size();
        let (w, h) = (wanted.0.ceil().max(1.0), wanted.1.ceil().max(1.0));
        if w * h <= MAX_SVG_RASTER && w < 16_000.0 && h < 16_000.0 {
            let key = (Arc::as_ptr(tree) as usize, w as u32, h as u32);
            if !self.cache.svg_rasters.contains_key(&key) {
                let Some(mut raster) = Pixmap::new(w as u32, h as u32) else { return };
                render_svg(tree, Transform::from_scale(w / size.width(), h / size.height()), &mut raster);
                self.cache.picture_bytes += raster.data().len();
                self.cache.svg_rasters.insert(key, Arc::new(raster));
            }
            if let Some(raster) = self.cache.svg_rasters.get(&key) {
                draw_raster(canvas, raster, place, to_page);
            }
            return;
        }
        // At a strong zoom only the visible part is worth rasterizing.
        let Some(mut layer) = Pixmap::new(canvas.pixmap.width(), canvas.pixmap.height()) else { return };
        let (x, y, width, height) = place.whole;
        let transform = canvas.local(to_page).pre_translate(x, y).pre_scale(width / size.width(), height / size.height());
        render_svg(tree, transform, &mut layer);
        let pattern = Pattern::new(layer.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, place.opacity, Transform::identity());
        let Some(back) = canvas.local(to_page).invert() else { return };
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.shader = pattern;
        paint.shader.transform(back);
        let transform = canvas.local(to_page);
        let (mut pixmap, mask) = canvas.parts();
        pixmap.fill_rect(place.area, &paint, transform, mask);
    }

    fn broken(&mut self, canvas: &mut Canvas, rect: tiny_skia::Rect, to_page: Transform) {
        let transform = canvas.local(to_page);
        let width = (self.scale as f32 * 0.75).max(1.0);
        let (mut pixmap, mask) = canvas.parts();
        pixmap.fill_rect(rect, &paint(BROKEN_FILL), transform, mask);
        let inset = width / 2.0;
        let edge = tiny_skia::Rect::from_ltrb(rect.left() + inset, rect.top() + inset, rect.right() - inset, rect.bottom() - inset);
        if let Some(edge) = edge {
            let stroke = tiny_skia::Stroke { width, ..Default::default() };
            pixmap.stroke_path(&PathBuilder::from_rect(edge), &paint(BROKEN_EDGE), &stroke, transform, mask);
        }
    }
}

/// A panic on a hostile drawing leaves it unfinished instead of stopping the program.
pub(crate) fn render_svg(tree: &usvg::Tree, transform: Transform, target: &mut Pixmap) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| resvg::render(tree, transform, &mut target.as_mut())));
}

/// `source` stretched over the whole picture, shown inside the area only.
fn draw_raster(canvas: &mut Canvas, source: &Pixmap, place: &Placement, to_page: Transform) {
    let (x, y, width, height) = place.whole;
    let (area, whole) = (place.area, tiny_skia::Rect::from_xywh(x, y, width, height));
    // A negative crop leaves empty margins: paint only where the picture is.
    let Some(visible) = whole.and_then(|w| area.intersect(&w)) else { return };
    let transform = Transform::from_row(width / source.width() as f32, 0.0, 0.0, height / source.height() as f32, x, y);
    let shader = Pattern::new(source.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, place.opacity, transform);
    let paint = Paint { shader, anti_alias: true, ..Paint::default() };
    let local = canvas.local(to_page);
    let (mut pixmap, mask) = canvas.parts();
    pixmap.fill_rect(visible, &paint, local, mask);
}
