//! Paints the items of each page.

use crate::fonts::Fonts;
use crate::media::Pictures;
use crate::{links, text, units};
use krilla::Document;
use krilla::geom::{PathBuilder, Transform};
use krilla::page::PageSettings;
use krilla::paint::FillRule;
use krilla::surface::Surface;
use rt_core::{Color, Error, Rect, Result};
use rt_document::{Media, MediaId};
use rt_scene::{FontSource, Item, Page, PathStep, Stroke};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Groups inside groups beyond this come from a damaged file.
const MAX_DEPTH: usize = 64;

/// What is shared by all pages of one export.
pub struct Context<'a> {
    pub fonts: Fonts<'a>,
    pub pictures: Pictures<'a>,
    pub archive: bool,
}

impl<'a> Context<'a> {
    pub fn new(media: &'a BTreeMap<MediaId, Arc<Media>>, fonts: &'a dyn FontSource, archive: bool) -> Self {
        Self { fonts: Fonts::new(fonts), pictures: Pictures::new(media, fonts, archive), archive }
    }

    pub fn page(&mut self, document: &mut Document, page: &Page, page_count: usize) -> Result<()> {
        // Limits of PDF/A and of common readers.
        let side = |v| units::pt(v).clamp(3.0, 14_400.0);
        let (width, height) = (side(page.size.width), side(page.size.height));
        let settings = PageSettings::from_wh(width, height).ok_or_else(|| Error::invalid("page", "size"))?;
        let mut out = document.start_page_with(settings);
        let mut surface = out.surface();
        if let Some(color) = page.background {
            let size = rt_core::Size::new(page.size.width, page.size.height);
            fill_rect(&mut surface, Rect { origin: Default::default(), size }, color);
        }
        let result = self.items(&mut surface, &page.items, 0);
        surface.finish();
        for link in &page.links {
            if let Some(annotation) = links::annotation(link, page_count) {
                out.add_annotation(annotation);
            }
        }
        result
    }

    fn items(&mut self, surface: &mut Surface, items: &[Item], depth: usize) -> Result<()> {
        for item in items {
            match item {
                Item::Glyphs(run) => text::draw(surface, &mut self.fonts, run, self.archive)?,
                Item::Rect { area, fill } => fill_rect(surface, *area, *fill),
                Item::Line { from, to, stroke } => {
                    path(surface, &[PathStep::Move(*from), PathStep::Line(*to)], None, Some(stroke));
                }
                Item::Path { path: steps, fill, stroke } => path(surface, steps, *fill, stroke.as_ref()),
                Item::Image { area, media, source, opacity } => self.pictures.draw(surface, *area, media, *source, *opacity),
                Item::Group { area, rotation, flip_horizontal, flip_vertical, clip, items } => {
                    if depth >= MAX_DEPTH {
                        return Err(Error::TooLarge("groups nested too deeply".into()));
                    }
                    let turn = turn(*area, *rotation, *flip_horizontal, *flip_vertical);
                    let clip_path = clip.then(|| units::rect(*area).and_then(units::rect_path));
                    // A clipped group without surface shows nothing.
                    if matches!(clip_path, Some(None)) {
                        continue;
                    }
                    if let Some(turn) = &turn {
                        surface.push_transform(turn);
                    }
                    let clipped = clip_path.flatten();
                    if let Some(clipped) = &clipped {
                        surface.push_clip_path(clipped, &FillRule::NonZero);
                    }
                    let result = self.items(surface, items, depth + 1);
                    if clipped.is_some() {
                        surface.pop();
                    }
                    if turn.is_some() {
                        surface.pop();
                    }
                    result?;
                }
            }
        }
        Ok(())
    }
}

/// Flip, then clockwise turn, both about the centre of `area`; `None` when nothing moves.
fn turn(area: Rect, degrees: f64, flip_horizontal: bool, flip_vertical: bool) -> Option<Transform> {
    let degrees = if degrees.is_finite() { degrees.rem_euclid(360.0) } else { 0.0 };
    if degrees == 0.0 && !flip_horizontal && !flip_vertical {
        return None;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (fx, fy) = (if flip_horizontal { -1.0 } else { 1.0 }, if flip_vertical { -1.0 } else { 1.0 });
    let (a, b, c, d) = (cos * fx, sin * fx, -sin * fy, cos * fy);
    let cx = f64::from(units::pt(area.origin.x)) + f64::from(units::pt(area.size.width)) / 2.0;
    let cy = f64::from(units::pt(area.origin.y)) + f64::from(units::pt(area.size.height)) / 2.0;
    let (tx, ty) = (cx - a * cx - c * cy, cy - b * cx - d * cy);
    Some(Transform::from_row(a as f32, b as f32, c as f32, d as f32, tx as f32, ty as f32))
}

fn fill_rect(surface: &mut Surface, area: Rect, color: Color) {
    if let Some(shape) = units::rect(area).and_then(units::rect_path) {
        surface.set_stroke(None);
        surface.set_fill(Some(units::fill(color)));
        surface.draw_path(&shape);
    }
}

fn path(surface: &mut Surface, steps: &[PathStep], fill: Option<Color>, stroke: Option<&Stroke>) {
    if fill.is_none() && stroke.is_none() {
        return;
    }
    let mut builder = PathBuilder::new();
    let mut open = false;
    for step in steps {
        // A damaged path may start without a move: its first point stands for it.
        match *step {
            PathStep::Move(p) => builder.move_to(units::pt(p.x), units::pt(p.y)),
            PathStep::Line(p) if !open => builder.move_to(units::pt(p.x), units::pt(p.y)),
            PathStep::Line(p) => builder.line_to(units::pt(p.x), units::pt(p.y)),
            PathStep::Curve(a, b, c) => {
                if !open {
                    builder.move_to(units::pt(a.x), units::pt(a.y));
                }
                builder.cubic_to(units::pt(a.x), units::pt(a.y), units::pt(b.x), units::pt(b.y), units::pt(c.x), units::pt(c.y));
            }
            PathStep::Close => builder.close(),
        }
        open = true;
    }
    let Some(shape) = builder.finish() else { return };
    surface.set_fill(fill.map(units::fill));
    surface.set_stroke(stroke.map(|s| units::stroke(s.color, units::pt(s.width), &s.dash)));
    surface.draw_path(&shape);
    surface.set_stroke(None);
}
