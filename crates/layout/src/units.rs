//! A column of blocks as a list of lines and table rows, with the spacing between them.
//! Cells, headers, notes and text frames are laid out this way.

use crate::measure::Measured;
use crate::table::TableBox;
use crate::types::ParaBox;
use rt_core::Length;
use rt_document::{Border, BorderStyle, Step};
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum UnitKind {
    Line { para: Arc<ParaBox>, line: usize },
    Row { table: Arc<TableBox>, row: usize },
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Unit {
    pub top: Length,
    pub height: Length,
    pub kind: UnitKind,
    /// Path of the block from the flow.
    pub path: Vec<Step>,
}

/// Room a border takes: its line and the gap to the text.
pub(crate) fn border_room(border: Option<Border>) -> Length {
    border.filter(|b| b.style != BorderStyle::None).map_or(Length::ZERO, |b| b.width + b.padding)
}

/// Two paragraphs with the same borders share one box.
pub(crate) fn joined(a: &ParaBox, b: &ParaBox) -> bool {
    a.borders == b.borders && a.left == b.left && a.right == b.right && a.borders != Default::default()
}

/// Space between two paragraphs, and the room of the borders that separate them.
pub(crate) fn gap(previous: Option<&ParaBox>, next: Option<&ParaBox>) -> Length {
    let same_style = matches!((previous, next), (Some(a), Some(b)) if a.style == b.style);
    let after = previous.map_or(Length::ZERO, |p| if p.contextual && same_style { Length::ZERO } else { p.space_after });
    let before = next.map_or(Length::ZERO, |p| if p.contextual && same_style { Length::ZERO } else { p.space_before });
    let shared = matches!((previous, next), (Some(a), Some(b)) if joined(a, b));
    let borders = if shared {
        next.map_or(Length::ZERO, |p| border_room(p.borders.inside_horizontal))
    } else {
        previous.map_or(Length::ZERO, |p| border_room(p.borders.bottom)) + next.map_or(Length::ZERO, |p| border_room(p.borders.top))
    };
    let collapse = next.is_some_and(|p| p.collapse);
    let space = if collapse { after.max(before) } else { after + before };
    space + borders
}

/// Stacks measured blocks from the top; returns the units and the total height.
pub(crate) fn stack(blocks: impl Iterator<Item = Measured>) -> (Vec<Unit>, Length) {
    let mut units = Vec::new();
    let mut y = Length::ZERO;
    let mut previous: Option<Arc<ParaBox>> = None;
    for (index, block) in blocks.enumerate() {
        match block {
            Measured::Para(para) => {
                y += gap(previous.as_deref(), Some(&para));
                for (line, l) in para.lines.iter().enumerate() {
                    units.push(Unit {
                        top: y + l.top,
                        height: l.height,
                        kind: UnitKind::Line { para: para.clone(), line },
                        path: vec![Step::Block(index)],
                    });
                }
                y += para.height();
                previous = Some(para);
            }
            Measured::Table(table) => {
                y += gap(previous.take().as_deref(), None) + table.space.0;
                for (row, r) in table.rows.iter().enumerate() {
                    let kind = UnitKind::Row { table: table.clone(), row };
                    units.push(Unit { top: y, height: r.height, kind, path: vec![Step::Block(index)] });
                    y += r.height;
                }
                y += table.space.1;
            }
        }
    }
    // The space after the last paragraph is part of a cell, as in LibreOffice.
    y += gap(previous.as_deref(), None);
    (units, y)
}

/// A cell must end with a paragraph: after a table, an empty one takes no room, as in LibreOffice.
pub(crate) fn close_cell((mut units, content): (Vec<Unit>, Length)) -> (Vec<Unit>, Length) {
    if let [.., table, last] = units.as_mut_slice()
        && let UnitKind::Row { .. } = table.kind
        && let UnitKind::Line { para, .. } = &last.kind
        && let [line] = para.lines.as_slice()
        && line.runs.is_empty()
        && line.inline_drawings.is_empty()
        && line.anchored.is_empty()
        && line.after.is_none()
    {
        // The line stays, flat, so that the caret keeps its place.
        (last.top, last.height) = (table.top + table.height, Length::ZERO);
        let end = last.top;
        return (units, end);
    }
    (units, content)
}
