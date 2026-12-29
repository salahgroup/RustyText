//! Walks the items of a page, keeping the transform and the clip of the groups.

use crate::MAX_GROUP_DEPTH;
use crate::cache::Cache;
use crate::canvas::Canvas;
use rt_core::{Point, Rect};
use rt_document::{Media, MediaId};
use rt_scene::{FontSource, Item};
use std::collections::BTreeMap;
use std::sync::Arc;
use tiny_skia::{FillRule, Mask, PathBuilder, Transform};

pub(crate) struct Painter<'a> {
    pub cache: &'a mut Cache,
    pub media: &'a BTreeMap<MediaId, Arc<Media>>,
    pub fonts: &'a dyn FontSource,
    /// Pixels per point.
    pub scale: f64,
}

impl Painter<'_> {
    pub fn px(&self, length: rt_core::Length) -> f32 {
        (length.to_pt() * self.scale).clamp(-1e7, 1e7) as f32
    }

    pub fn point(&self, p: Point) -> (f32, f32) {
        (self.px(p.x), self.px(p.y))
    }

    pub fn rect(&self, r: &Rect) -> Option<tiny_skia::Rect> {
        let (x, y) = self.point(r.origin);
        tiny_skia::Rect::from_xywh(x, y, self.px(r.size.width), self.px(r.size.height))
    }

    /// `to_page` turns the pixels of the current group into pixels of the full page.
    pub fn items(&mut self, canvas: &mut Canvas, items: &[Item], to_page: Transform, depth: usize) {
        for item in items {
            match item {
                Item::Glyphs(run) => self.glyphs(canvas, run, to_page),
                Item::Rect { area, fill } => self.fill_rect(canvas, area, *fill, to_page),
                Item::Line { from, to, stroke } => self.line(canvas, *from, *to, stroke, to_page),
                Item::Path { path, fill, stroke } => self.path(canvas, path, *fill, stroke.as_ref(), to_page),
                Item::Image { area, media, source, opacity } => self.image(canvas, area, media, *source, *opacity, to_page),
                Item::Group { area, rotation, flip_horizontal, flip_vertical, clip, items } => {
                    if depth >= MAX_GROUP_DEPTH {
                        continue;
                    }
                    let Some(rect) = self.rect(area) else {
                        // An empty area clips everything away, but still has a centre to turn around.
                        if !*clip {
                            let inner = self.turned(area, *rotation, *flip_horizontal, *flip_vertical).post_concat(to_page);
                            self.items(canvas, items, inner, depth + 1);
                        }
                        continue;
                    };
                    let inner = self.turned(area, *rotation, *flip_horizontal, *flip_vertical).post_concat(to_page);
                    let outer = canvas.clip.clone();
                    if *clip {
                        canvas.clip = clipped(canvas, rect, inner);
                        if canvas.clip.is_none() {
                            canvas.clip = outer;
                            continue;
                        }
                    }
                    self.items(canvas, items, inner, depth + 1);
                    canvas.clip = outer;
                }
            }
        }
    }

    /// Flips then turns around the centre of `area`, clockwise.
    fn turned(&self, area: &Rect, rotation: f64, horizontal: bool, vertical: bool) -> Transform {
        let (x, y) = self.point(area.origin);
        let (cx, cy) = (x + self.px(area.size.width) / 2.0, y + self.px(area.size.height) / 2.0);
        let angle = if rotation.is_finite() { (rotation % 360.0) as f32 } else { 0.0 };
        let sign = |flip: bool| if flip { -1.0 } else { 1.0 };
        Transform::from_translate(-cx, -cy)
            .post_scale(sign(horizontal), sign(vertical))
            .post_concat(Transform::from_rotate(angle))
            .post_translate(cx, cy)
    }
}

/// The current clip cut by a rectangle; `None` when nothing would remain.
fn clipped(canvas: &Canvas, rect: tiny_skia::Rect, to_page: Transform) -> Option<Arc<Mask>> {
    let path = PathBuilder::from_rect(rect);
    let transform = canvas.local(to_page);
    let bounds = path.clone().transform(transform)?.bounds();
    let (w, h) = (canvas.pixmap.width(), canvas.pixmap.height());
    if bounds.right() <= 0.0 || bounds.bottom() <= 0.0 || bounds.left() >= w as f32 || bounds.top() >= h as f32 {
        return None;
    }
    let mask = match &canvas.clip {
        Some(outer) => {
            let mut mask = Mask::clone(outer);
            mask.intersect_path(&path, FillRule::Winding, true, transform);
            mask
        }
        None => {
            let mut mask = Mask::new(w, h)?;
            mask.fill_path(&path, FillRule::Winding, true, transform);
            mask
        }
    };
    Some(Arc::new(mask))
}
