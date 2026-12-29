//! Glyph runs, kept as real text so that it can be copied and searched.

use crate::fonts::{Face, Fonts};
use crate::units;
use krilla::geom::{Point, Transform};
use krilla::paint::{LineJoin, Stroke};
use krilla::surface::{Location, Surface};
use krilla::text::{Glyph, GlyphId};
use rt_core::Result;
use rt_scene::GlyphRun;
use std::borrow::Cow;
use std::ops::Range;

/// Slant of a fake italic, about 12 degrees.
const SLANT: f32 = 0.21;
/// Outline added by a fake bold, as a share of the font size.
const BOLD: f32 = 1.0 / 30.0;

/// Positions in ems, as krilla wants them.
#[derive(Debug)]
struct Placed {
    id: u32,
    text: Range<usize>,
    advance: f32,
    dx: f32,
    up: f32,
}

impl Glyph for Placed {
    fn glyph_id(&self) -> GlyphId {
        GlyphId::new(self.id)
    }
    fn text_range(&self) -> Range<usize> {
        self.text.clone()
    }
    fn x_advance(&self, size: f32) -> f32 {
        self.advance * size
    }
    fn x_offset(&self, size: f32) -> f32 {
        self.dx * size
    }
    fn y_offset(&self, size: f32) -> f32 {
        self.up * size
    }
    fn y_advance(&self, _size: f32) -> f32 {
        0.0
    }
    fn location(&self) -> Option<Location> {
        None
    }
}

pub fn draw(surface: &mut Surface, fonts: &mut Fonts, run: &GlyphRun, archive: bool) -> Result<()> {
    let size = units::pt(run.size).min(10_000.0);
    if size <= 0.0 || run.glyphs.is_empty() {
        return Ok(());
    }
    let face = fonts.get(run.font, &run.variations)?;
    let scale = if run.scale.is_finite() && run.scale > 0.0 { run.scale.clamp(0.01, 100.0) as f32 } else { 1.0 };
    let slant = if run.fake_italic { SLANT } else { 0.0 };
    let text = searchable(&run.text);
    let glyphs = place(run, &face, size, scale, slant);

    let mut start = units::point(run.origin);
    let moved = scale != 1.0 || slant != 0.0;
    if moved {
        surface.push_transform(&Transform::from_row(scale, 0.0, -slant, 1.0, start.x, start.y));
        start = Point::from_xy(0.0, 0.0);
    }
    // A translucent bold must not show where its outline covers its fill.
    let layered = run.fake_bold && run.color.a < 255;
    let mut color = run.color;
    if layered {
        surface.push_opacity(units::alpha(color));
        color.a = 255;
    }
    let fill = units::fill(color);
    let stroke = run.fake_bold.then(|| Stroke { line_join: LineJoin::Round, ..units::stroke(color, size * BOLD, &[]) });
    surface.set_fill(Some(fill));
    surface.set_stroke(stroke);
    emit(surface, start, &glyphs, &face, &text, size, archive);
    surface.set_stroke(None);
    if layered {
        surface.pop();
    }
    if moved {
        surface.pop();
    }
    Ok(())
}

/// PDF/A forbids text made of the missing glyph or of a font that may not be embedded: those are drawn as shapes.
fn emit(surface: &mut Surface, start: Point, glyphs: &[Placed], face: &Face, text: &str, size: f32, archive: bool) {
    if !archive && !face.primed.get() && glyphs.iter().any(|g| g.id == 0) {
        prime(surface, face, size);
    }
    let as_shape = |g: &Placed| archive && (g.id == 0 || face.restricted);
    let mut x = start.x;
    for part in glyphs.chunk_by(|a, b| as_shape(a) == as_shape(b)) {
        let shapes = part.first().is_some_and(as_shape);
        surface.draw_glyphs(Point::from_xy(x, start.y), part, face.font.clone(), text, size, shapes);
        x += part.iter().map(|g| g.advance * size).sum::<f32>();
    }
}

/// Readers ignore the character map of the missing glyph. Giving it, once and outside of the page, a character that no
/// text uses makes every real use carry its own characters.
fn prime(surface: &mut Surface, face: &Face, size: f32) {
    let stand_in = "\u{FFFD}";
    let glyph = Placed { id: 0, text: 0..stand_in.len(), advance: 0.0, dx: 0.0, up: 0.0 };
    surface.draw_glyphs(Point::from_xy(-100_000.0, -100_000.0), &[glyph], face.font.clone(), stand_in, size, false);
    face.primed.set(true);
}

/// Characters that PDF cannot map are replaced by others of the same length.
fn searchable(text: &str) -> Cow<'_, str> {
    if !text.contains(['\0', '\u{FEFF}', '\u{FFFE}']) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.replace('\0', " ").replace(['\u{FEFF}', '\u{FFFE}'], "\u{200B}"))
}

/// Glyphs in the frame of the run, after its stretch and slant are undone.
fn place(run: &GlyphRun, face: &Face, size: f32, scale: f32, slant: f32) -> Vec<Placed> {
    let ranges = clusters(run);
    let mut pen = 0.0;
    run.glyphs
        .iter()
        .zip(ranges)
        .map(|(glyph, text)| {
            let down = units::pt(glyph.y);
            let x = (units::pt(glyph.x) + slant * down) / scale;
            let advance = units::pt(glyph.advance) / scale;
            let id = u32::from(glyph.id);
            let placed = Placed {
                id: if id < face.glyph_count { id } else { 0 },
                text,
                advance: advance / size,
                dx: (x - pen) / size,
                up: -down / size,
            };
            pen += advance;
            placed
        })
        .collect()
}

/// Bytes of the text shown by each glyph: from its cluster to the next one, whatever the direction.
fn clusters(run: &GlyphRun) -> Vec<Range<usize>> {
    let boundary = |at: u32| {
        let mut at = (at as usize).min(run.text.len());
        while !run.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let mut starts: Vec<usize> = run.glyphs.iter().map(|g| boundary(g.cluster)).collect();
    starts.sort_unstable();
    starts.dedup();
    run.glyphs
        .iter()
        .map(|g| {
            let start = boundary(g.cluster);
            let next = starts.partition_point(|s| *s <= start);
            let end = starts.get(next).copied().unwrap_or(run.text.len());
            // Characters before the first cluster belong to it.
            let start = if starts.first() == Some(&start) { 0 } else { start };
            start..end
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rt_core::{Color, Length, Point};
    use rt_scene::{FontId, Glyph};

    fn run(text: &str, clusters: &[u32]) -> GlyphRun {
        let glyph = |&cluster| Glyph { id: 1, x: Length::ZERO, y: Length::ZERO, advance: Length::ZERO, cluster };
        GlyphRun {
            font: FontId(0),
            size: Length::pt(10.0),
            color: Color::BLACK,
            origin: Point::default(),
            scale: 1.0,
            fake_bold: false,
            fake_italic: false,
            variations: Vec::new(),
            glyphs: clusters.iter().map(glyph).collect(),
            text: text.into(),
        }
    }

    #[test]
    fn clusters_cover_the_text_in_both_directions() {
        assert_eq!(super::clusters(&run("office", &[0, 1, 4, 5])), [0..1, 1..4, 4..5, 5..6]);
        assert_eq!(super::clusters(&run("אבג", &[4, 2, 0])), [4..6, 2..4, 0..2]);
        assert_eq!(super::clusters(&run("abc", &[1, 1, 2])), [0..2, 0..2, 2..3]);
    }

    #[test]
    fn hostile_clusters_stay_on_characters() {
        assert_eq!(super::clusters(&run("é€", &[1, 3, 900])), [0..2, 2..5, 5..5]);
    }

    #[test]
    fn unmappable_characters_keep_their_length() {
        let text = searchable("a\0b\u{FEFF}c");
        assert_eq!(text, "a b\u{200B}c");
    }
}
