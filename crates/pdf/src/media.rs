//! Pictures of the document: each is read once, and drawn cropped, faded or replaced by a gray frame.

use crate::raster::{self, Budget};
use crate::svg::{self, Svg};
use crate::units;
use krilla::geom::{Size, Transform};
use krilla::image::Image;
use krilla::num::NormalizedF32;
use krilla::paint::FillRule;
use krilla::surface::Surface;
use rt_core::{Color, Rect};
use rt_document::{Media, MediaId};
use rt_scene::{FontSource, Insets01};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

/// Decoded bytes held at once by one export; further pictures become frames.
const MAX_DECODED: u64 = 1 << 30;

#[derive(Clone)]
enum Picture {
    Raster(Image),
    Vector(Rc<Svg>),
    Broken,
}

/// Windows metafiles, which older files hold, turned into SVG.
fn metafile_svg(bytes: &[u8]) -> Option<Vec<u8>> {
    let placeable = bytes.starts_with(&[0xd7, 0xcd, 0xc6, 0x9a]);
    let plain = matches!(bytes, [1 | 2, 0, 9, 0, ..]);
    let enhanced = bytes.starts_with(&[1, 0, 0, 0]) && bytes.get(40..44) == Some(b" EMF");
    if !(placeable || plain || enhanced) {
        return None;
    }
    metafile::to_svg(bytes, metafile::RenderOptions::default()).ok().map(|r| r.svg.into_bytes())
}

pub struct Pictures<'a> {
    media: &'a BTreeMap<MediaId, Arc<Media>>,
    by_id: HashMap<&'a MediaId, Picture>,
    by_bytes: HashMap<&'a [u8], Picture>,
    loader: svg::Loader<'a>,
    budget: Budget,
}

impl<'a> Pictures<'a> {
    pub fn new(media: &'a BTreeMap<MediaId, Arc<Media>>, fonts: &'a dyn FontSource, archive: bool) -> Self {
        Self {
            media,
            by_id: HashMap::new(),
            by_bytes: HashMap::new(),
            loader: svg::Loader::new(fonts, archive),
            budget: Budget(MAX_DECODED),
        }
    }

    fn get(&mut self, id: &MediaId) -> Picture {
        let Some((id, media)) = self.media.get_key_value(id) else { return Picture::Broken };
        if let Some(picture) = self.by_id.get(id) {
            return picture.clone();
        }
        let picture = match self.by_bytes.get(media.bytes.as_slice()) {
            Some(picture) => picture.clone(),
            None => self.read(media),
        };
        self.by_bytes.insert(&media.bytes, picture.clone());
        self.by_id.insert(id, picture.clone());
        picture
    }

    fn read(&mut self, media: &Media) -> Picture {
        let converted = metafile_svg(&media.bytes);
        let picture = if let Some(converted) = &converted {
            self.loader.load(converted).map(|s| Picture::Vector(Rc::new(s)))
        } else if svg::looks_like(&media.mime, &media.bytes) {
            self.loader.load(&media.bytes).map(|s| Picture::Vector(Rc::new(s)))
        } else {
            raster::load(&media.bytes, self.loader.archive, &mut self.budget).map(Picture::Raster)
        };
        picture.unwrap_or(Picture::Broken)
    }

    pub fn draw(&mut self, surface: &mut Surface, area: Rect, id: &MediaId, source: Insets01, opacity: f64) {
        let Some(frame) = units::rect(area) else { return };
        let opacity = if opacity.is_finite() { opacity.clamp(0.0, 1.0) as f32 } else { 1.0 };
        let Some(opacity) = NormalizedF32::new(opacity) else { return };
        let picture = self.get(id);
        if matches!(picture, Picture::Broken) {
            return gray_frame(surface, frame);
        }
        // The whole picture is larger than the area by what is cut off.
        let (horizontal, vertical) = (share(source.left, source.right), share(source.top, source.bottom));
        let (width, height) = (frame.width() / horizontal.1, frame.height() / vertical.1);
        let Some(size) = Size::from_wh(width, height) else { return };
        let cropped = horizontal != (0.0, 1.0) || vertical != (0.0, 1.0);
        let clip = units::rect_path(frame).filter(|_| cropped);
        if let Some(clip) = &clip {
            surface.push_clip_path(clip, &FillRule::NonZero);
        }
        surface.push_opacity(opacity);
        surface.push_transform(&Transform::from_translate(frame.left() - horizontal.0 * width, frame.top() - vertical.0 * height));
        match picture {
            Picture::Raster(image) => surface.draw_image(image, size),
            Picture::Vector(svg) => svg.draw(surface, size),
            Picture::Broken => {}
        }
        surface.pop();
        surface.pop();
        if clip.is_some() {
            surface.pop();
        }
    }
}

/// Start and length of the visible part along one side; nonsense shows everything.
fn share(before: f64, after: f64) -> (f32, f32) {
    let visible = 1.0 - before - after;
    if before.is_finite() && after.is_finite() && (0.001..=100.0).contains(&visible) && before.abs() <= 100.0 {
        (before as f32, visible as f32)
    } else {
        (0.0, 1.0)
    }
}

fn gray_frame(surface: &mut Surface, frame: krilla::geom::Rect) {
    let Some(shape) = units::rect_path(frame) else { return };
    surface.set_fill(Some(units::fill(Color::rgb(0xe6, 0xe6, 0xe6))));
    surface.set_stroke(Some(units::stroke(Color::rgb(0x80, 0x80, 0x80), 1.0, &[])));
    surface.draw_path(&shape);
    surface.set_stroke(None);
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn crops_are_checked() {
        assert_eq!(share(0.25, 0.25), (0.25, 0.5));
        assert_eq!(share(-0.5, 0.0), (-0.5, 1.5));
        assert_eq!(share(0.6, 0.6), (0.0, 1.0));
        assert_eq!(share(f64::NAN, 0.0), (0.0, 1.0));
    }
}
