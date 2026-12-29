//! What to draw, once the layout is done: pages holding positioned glyphs, lines and pictures.
//! The layout engine produces a [`Page`]; the screen, the PDF export and the printer only read it.

use rt_core::{Color, Length, Point, Rect, Size};
use rt_document::MediaId;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Index in the font store of the layout engine; the store gives the bytes and the face index.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct FontId(pub u32);

/// Gives a renderer the font files used by a scene.
pub trait FontSource {
    /// Bytes of the file and index of the face in it.
    fn font(&self, id: FontId) -> Option<(Arc<Vec<u8>>, u32)>;
    /// Every font file at hand, each once, for text that names its fonts itself, such as inside an SVG picture.
    fn files(&self) -> Vec<(Arc<Vec<u8>>, u32)>;
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Page {
    pub size: Size,
    pub background: Option<Color>,
    /// In painting order: the first is at the back.
    pub items: Vec<Item>,
    pub links: Vec<Link>,
}

/// A clickable area, for the screen and for PDF.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Link {
    pub area: Rect,
    pub target: LinkTarget,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum LinkTarget {
    Url(String),
    Page { index: usize, at: Point },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Item {
    Glyphs(GlyphRun),
    Rect {
        area: Rect,
        fill: Color,
    },
    Line {
        from: Point,
        to: Point,
        stroke: Stroke,
    },
    Path {
        path: Vec<PathStep>,
        fill: Option<Color>,
        stroke: Option<Stroke>,
    },
    /// `area` is the visible part after cropping; `source` the part of the picture shown, as shares from 0 to 1.
    Image {
        area: Rect,
        media: MediaId,
        source: Insets01,
        opacity: f64,
    },
    /// Children turn around the centre of `area` and are cut at its edges when `clip`.
    Group {
        area: Rect,
        rotation: f64,
        flip_horizontal: bool,
        flip_vertical: bool,
        clip: bool,
        items: Vec<Item>,
    },
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Insets01 {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// Glyphs of one font, size and colour on one baseline.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct GlyphRun {
    pub font: FontId,
    pub size: Length,
    pub color: Color,
    pub origin: Point,
    /// Horizontal stretch, 1.0 being normal.
    pub scale: f64,
    /// The font has no bold or slanted face: the renderer thickens or slants it.
    pub fake_bold: bool,
    pub fake_italic: bool,
    /// Weight and other axes of a variable font.
    pub variations: Vec<([u8; 4], f32)>,
    /// Shared, like `text`, so that a page can be painted again without copying them.
    pub glyphs: Arc<[Glyph]>,
    /// Characters shown, so that text can be copied from the PDF.
    pub text: Arc<str>,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Glyph {
    pub id: u16,
    /// From the origin of the run.
    pub x: Length,
    pub y: Length,
    pub advance: Length,
    /// Start in [`GlyphRun::text`] of the characters it stands for.
    pub cluster: u32,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stroke {
    pub color: Color,
    pub width: Length,
    /** Lengths drawn and skipped in turn; empty for a full line. */
    pub dash: Vec<Length>,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum PathStep {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

impl Page {
    pub fn new(size: Size) -> Self {
        Self { size, background: None, items: Vec::new(), links: Vec::new() }
    }
}
