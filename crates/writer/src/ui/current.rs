//! What the controls show for the selection; `None` or off when it mixes several values.

use crate::session::Session;
use rt_core::Color;
use rt_document::{Alignment, LineSpacing, ParaFormat, StyleId, UnderlineStyle, VerticalPosition};
use rt_editor::ListKind;

pub struct Current {
    pub font: Option<String>,
    pub size: Option<f64>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub superscript: bool,
    pub subscript: bool,
    pub color: Option<Color>,
    pub highlight: Option<Color>,
    pub alignment: Option<Alignment>,
    /// Multiple of the line, when every paragraph uses the same one.
    pub spacing: Option<f64>,
    /// Format of the paragraph of the caret, for the panel and the ruler.
    pub para: ParaFormat,
    pub style: Option<StyleId>,
    pub list: Option<ListKind>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub in_table: bool,
    pub tracking: bool,
}

impl Current {
    pub fn read(session: &Session) -> Self {
        let doc = session.doc();
        let state = session.editor().state();
        let paragraph = doc.paragraph(&session.range().head).cloned().unwrap_or_default();
        let chars = &state.char;
        Self {
            font: chars.font.clone(),
            size: chars.size.map(|s| s.to_pt()),
            bold: chars.bold == Some(true),
            italic: chars.italic == Some(true),
            underline: chars.underline.is_some_and(|u| u.style != UnderlineStyle::None),
            strike: chars.strike == Some(true),
            superscript: chars.position == Some(VerticalPosition::Superscript),
            subscript: chars.position == Some(VerticalPosition::Subscript),
            color: chars.color.flatten(),
            highlight: chars.highlight.flatten(),
            alignment: state.para.alignment,
            spacing: match state.para.line_spacing {
                Some(LineSpacing::Proportional(k)) => Some(k),
                _ => None,
            },
            para: doc.para_format(&paragraph),
            style: state.style,
            list: state.list,
            can_undo: state.can_undo,
            can_redo: state.can_redo,
            in_table: state.in_table,
            tracking: state.track_changes,
        }
    }
}
