//! Measured boxes: what a block becomes for a given width, before it is put on a page.

use rt_core::{Color, Length, Rect};
use rt_document::{Borders, Drawing, NoteId, Shading, StyleId};
use rt_scene::GlyphRun;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Break {
    Page,
    Column,
}

/// A filled area behind or in front of the glyphs of a line: highlight, underline, strike.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Deco {
    pub area: Rect,
    pub color: Color,
    pub behind: bool,
}

/// Where the characters `start..end` of the paragraph are on a line. There is one per character of the
/// document, so it is kept to 16 bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct CaretBox {
    start: u32,
    left: i32,
    right: i32,
    len: u16,
    pub rtl: bool,
}

/// A line is at most as wide as a page, far inside the range of 32 bits.
fn narrow(v: Length) -> i32 {
    i32::try_from(v.0).unwrap_or(if v.0 < 0 { i32::MIN } else { i32::MAX })
}

impl CaretBox {
    pub(crate) fn new(start: usize, end: usize, left: Length, right: Length, rtl: bool) -> Self {
        Self {
            start: u32::try_from(start).unwrap_or(u32::MAX),
            len: u16::try_from(end.saturating_sub(start)).unwrap_or(u16::MAX),
            left: narrow(left),
            right: narrow(right),
            rtl,
        }
    }

    pub(crate) fn start(&self) -> usize {
        self.start as usize
    }

    pub(crate) fn end(&self) -> usize {
        self.start() + usize::from(self.len)
    }

    pub(crate) fn left(&self) -> Length {
        Length(i64::from(self.left))
    }

    pub(crate) fn right(&self) -> Length {
        Length(i64::from(self.right))
    }

    pub(crate) fn widen_to(&mut self, right: Length) {
        self.right = narrow(right);
    }

    pub(crate) fn shift(&mut self, by: Length) {
        (self.left, self.right) = (narrow(self.left() + by), narrow(self.right() + by));
    }
}

/// One line; horizontal places are from the left of the column, vertical ones from the top of the line.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct LineBox {
    /// From the top of the paragraph, spacing excluded.
    pub top: Length,
    pub height: Length,
    /// Space of proportional spacing under the text, which may hang below the foot of a page.
    pub overhang: Length,
    pub baseline: Length,
    /// Origins are relative: `x` from the column, `y` from the top of the line.
    pub runs: Vec<GlyphRun>,
    pub decos: Vec<Deco>,
    /// In visual order.
    pub carets: Vec<CaretBox>,
    pub start: usize,
    pub end: usize,
    /// Caret place when the line holds no character.
    pub home: Length,
    pub notes: Vec<NoteId>,
    pub inline_drawings: Vec<(Rect, Arc<Drawing>)>,
    /// Floating drawings anchored on this line, with the horizontal place of the anchor.
    pub anchored: Vec<(Length, Arc<Drawing>)>,
    pub links: Vec<(Rect, String)>,
    pub bookmarks: Vec<String>,
    pub after: Option<Break>,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct ParaBox {
    pub lines: Vec<LineBox>,
    /// The larger of two neighbouring spaces counts, not their sum.
    pub collapse: bool,
    pub space_before: Length,
    pub space_after: Length,
    pub contextual: bool,
    pub style: StyleId,
    pub keep_next: bool,
    pub keep_together: bool,
    pub orphans: usize,
    pub widows: usize,
    pub break_before: bool,
    pub borders: Borders,
    pub shading: Shading,
    /// Horizontal extent of borders and background.
    pub left: Length,
    pub right: Length,
    /// Outline level and text, for headings.
    pub heading: Option<(u8, String)>,
}

impl ParaBox {
    pub(crate) fn height(&self) -> Length {
        self.lines.last().map_or(Length::ZERO, |l| l.top + l.height)
    }
}
