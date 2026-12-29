//! Paints a page into pixels, on the processor.

mod cache;
mod canvas;
mod colr;
mod glyph;
mod items;
pub mod picture;
mod picture_draw;
mod shape;
mod text;

use canvas::Canvas;
pub use picture_draw::{BROKEN_EDGE, BROKEN_FILL, whole_picture};
use rt_core::Rect;
use rt_document::{Media, MediaId};
use rt_scene::{FontSource, Page};
pub use shape::{dashes, length as path_length};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Groups nested deeper than this are not drawn, on screen or in PDF.
pub const MAX_GROUP_DEPTH: usize = 12;
/// Horizontal shift per unit of height of a faked italic, 12 degrees.
pub const ITALIC_SKEW: f32 = 0.2126;
/// Width of the outline added to a faked bold, as a share of the font size.
pub const BOLD_STROKE: f32 = 1.0 / 24.0;
/// Largest picture returned; a bigger request is rendered at a smaller scale.
pub const MAX_PIXELS: f64 = 40_000_000.0;

/// Straight RGBA, 8 bits, from top to bottom.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Keeps glyph outlines and decoded pictures between two calls.
#[derive(Default)]
pub struct Renderer {
    cache: cache::Cache,
}

impl Renderer {
    /// `scale` is in pixels per point: 96 dpi is 96.0 / 72.0.
    pub fn page(&mut self, page: &Page, media: &BTreeMap<MediaId, Arc<Media>>, fonts: &dyn FontSource, scale: f64) -> Image {
        let area = Rect { origin: Default::default(), size: page.size };
        self.region(page, media, fonts, scale, area)
    }

    /// Only the part of the page inside `area`, for strong zooms. The area is widened to whole pixels of the full
    /// page at this scale, so that neighbouring regions join exactly.
    pub fn region(&mut self, page: &Page, media: &BTreeMap<MediaId, Arc<Media>>, fonts: &dyn FontSource, scale: f64, area: Rect) -> Image {
        let empty = Image { width: 0, height: 0, pixels: Vec::new() };
        if !(scale.is_finite() && scale > 0.0) {
            return empty;
        }
        let (w, h) = (area.size.width.to_pt().max(0.0), area.size.height.to_pt().max(0.0));
        // Too large a request keeps its framing and loses resolution.
        let scale = scale.min((MAX_PIXELS / (w * h).max(1e-9)).sqrt()).min(32_000.0 / w.max(h).max(1e-9));
        let span = |from: f64, len: f64| {
            let start = (from * scale + 1e-6).floor();
            let end = ((from + len) * scale - 1e-6).ceil();
            (start.clamp(-1e9, 1e9) as i32, (end - start).clamp(0.0, 32_000.0) as u32)
        };
        let (x, width) = span(area.origin.x.to_pt(), w);
        let (y, height) = span(area.origin.y.to_pt(), h);
        let Some(mut canvas) = Canvas::new(x, y, width, height) else { return empty };
        canvas.clear(page.background.unwrap_or(rt_core::Color::WHITE));
        self.cache.trim();
        let mut painter = items::Painter { cache: &mut self.cache, media, fonts, scale };
        painter.items(&mut canvas, &page.items, tiny_skia::Transform::identity(), 0);
        canvas.into_image()
    }
}
