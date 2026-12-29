//! Outlines of a glyph and their coverage, pixel by pixel.

use crate::cache::FaceData;
use crate::canvas::{Bitmap, BitmapData};
use crate::{BOLD_STROKE, ITALIC_SKEW};
use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use zeno::{Command, Mask, Point, Transform};

/// How a glyph is deformed; `ppem` is the size in pixels.
#[derive(Clone, Copy)]
pub(crate) struct Shape {
    pub ppem: f32,
    pub stretch: f32,
    pub bold: bool,
    pub italic: bool,
}

impl FaceData {
    pub fn font(&self) -> Option<FontRef<'_>> {
        FontRef::from_index(&self.data, self.index).ok()
    }

    pub fn location(&self, font: &FontRef<'_>) -> Location {
        font.axes().location(self.variations.iter().filter(|v| v.1.is_finite()).map(|&(tag, value)| (skrifa::Tag::new(&tag), value)))
    }
}

/// Collects an outline, y going up.
#[derive(Default)]
struct Pen(Vec<Command>);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::MoveTo(Point::new(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::LineTo(Point::new(x, y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.push(Command::QuadTo(Point::new(a, b), Point::new(x, y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.push(Command::CurveTo(Point::new(a, b), Point::new(c, d), Point::new(x, y)));
    }
    fn close(&mut self) {
        self.0.push(Command::Close);
    }
}

fn outline(face: &FaceData, glyph: u16, ppem: f32) -> Option<Vec<Command>> {
    let font = face.font()?;
    let location = face.location(&font);
    let mut pen = Pen::default();
    let settings = DrawSettings::unhinted(Size::new(ppem), &location);
    font.outline_glyphs().get(GlyphId::new(u32::from(glyph)))?.draw(settings, &mut pen).ok()?;
    (!pen.0.is_empty()).then_some(pen.0)
}

/// Anti-aliased coverage of a glyph whose pen is `offset` pixels right and below a whole pixel.
pub(crate) fn coverage(face: &FaceData, glyph: u16, shape: &Shape, offset: (f32, f32)) -> Option<Bitmap> {
    let commands = outline(face, glyph, shape.ppem)?;
    let skew = if shape.italic { ITALIC_SKEW } else { 0.0 };
    let transform = Transform::new(shape.stretch, 0.0, skew, -1.0, offset.0, offset.1);
    let fill = Mask::new(&commands).transform(Some(transform)).render();
    let mut parts = vec![fill];
    if shape.bold {
        // The stroke is widened before the transform, so is given in glyph units.
        let stroke = zeno::Stroke::new(shape.ppem * BOLD_STROKE);
        parts.push(Mask::new(&commands).style(stroke).transform(Some(transform)).render());
    }
    Some(union(parts))
}

/// Keeps the strongest coverage of several masks.
fn union(mut parts: Vec<(Vec<u8>, zeno::Placement)>) -> Bitmap {
    let single =
        |data, p: zeno::Placement| Bitmap { left: p.left, top: p.top, width: p.width, height: p.height, data: BitmapData::Coverage(data) };
    if let [_] = parts.as_slice()
        && let Some((data, place)) = parts.pop()
    {
        return single(data, place);
    }
    let left = parts.iter().map(|p| p.1.left).min().unwrap_or(0);
    let top = parts.iter().map(|p| p.1.top).min().unwrap_or(0);
    let right = parts.iter().map(|p| p.1.left + p.1.width as i32).max().unwrap_or(0);
    let bottom = parts.iter().map(|p| p.1.top + p.1.height as i32).max().unwrap_or(0);
    let (width, height) = ((right - left) as u32, (bottom - top) as u32);
    let mut all = vec![0u8; (width * height) as usize];
    for (data, p) in &parts {
        for (row, line) in data.chunks_exact((p.width as usize).max(1)).enumerate() {
            let at = (p.top - top) as usize * width as usize + row * width as usize + (p.left - left) as usize;
            for (d, &s) in all.iter_mut().skip(at).zip(line) {
                *d = (*d).max(s);
            }
        }
    }
    single(all, zeno::Placement { left, top, width, height })
}

/// The deformed outline as a path around the pen, y going down.
pub(crate) fn path(face: &FaceData, glyph: u16, shape: &Shape) -> Option<tiny_skia::Path> {
    let skew = if shape.italic { ITALIC_SKEW } else { 0.0 };
    let map = |p: Point| (p.x * shape.stretch + p.y * skew, -p.y);
    let mut builder = tiny_skia::PathBuilder::new();
    for command in outline(face, glyph, shape.ppem)? {
        match command {
            Command::MoveTo(p) => builder.move_to(map(p).0, map(p).1),
            Command::LineTo(p) => builder.line_to(map(p).0, map(p).1),
            Command::QuadTo(a, p) => builder.quad_to(map(a).0, map(a).1, map(p).0, map(p).1),
            Command::CurveTo(a, b, p) => builder.cubic_to(map(a).0, map(a).1, map(b).0, map(b).1, map(p).0, map(p).1),
            Command::Close => builder.close(),
        }
    }
    builder.finish()
}
