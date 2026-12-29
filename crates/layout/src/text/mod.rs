//! From a paragraph to positioned lines.

mod breaker;
mod compose;
mod faces;
mod input;
mod marks;
mod prepare;
mod shape;

pub(crate) use input::Values;
pub(crate) use shape::Shaper;

use rt_core::Length;
use rt_document::Paragraph;

/// Horizontal room for a line, from the left of the column.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Slot {
    pub left: Length,
    pub right: Length,
    /// Pushes the line down, to pass under a drawing.
    pub skip: Length,
}

/// Room left by floating drawings for a line at `top` (from the top of the paragraph) of height `height`:
/// the first piece of the row, or the one following the piece given.
pub(crate) type Slots<'a> = dyn Fn(Length, Length, Option<Slot>) -> Option<Slot> + 'a;

pub(crate) use compose::layout_paragraph;
pub(crate) use prepare::paragraph_widths;

/// Everything needed to measure one paragraph.
pub(crate) struct ParaRequest<'a> {
    pub paragraph: &'a Paragraph,
    pub width: Length,
    pub values: &'a Values,
    pub slots: Option<&'a Slots<'a>>,
}
