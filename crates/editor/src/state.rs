//! What the toolbar shows.

use crate::access;
use crate::para;
use crate::select::{self, Span};
use crate::{Editor, ListKind};
use rt_document::{CharFormat, CharProps, ListId, MarkKind, ParaFormat, ParaProps, Paragraph, Range, Step, StyleId};

/// What the toolbar shows for the selection. A property that differs inside the selection is `None`.
/// Formats are the effective ones, styles included.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct State {
    pub char: CharProps,
    pub para: ParaProps,
    pub style: Option<StyleId>,
    /// Character style common to the selection.
    pub char_style: Option<StyleId>,
    pub list: Option<ListKind>,
    pub list_id: Option<ListId>,
    pub list_level: Option<u8>,
    pub in_table: bool,
    /// Rows and columns of a selection of cells.
    pub cells: Option<(usize, usize)>,
    /// Address of the link at the start of the selection.
    pub link: Option<String>,
    pub has_selection: bool,
    pub track_changes: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

fn char_props(f: CharFormat) -> CharProps {
    CharProps {
        font: Some(f.font),
        font_asian: f.font_asian,
        font_complex: f.font_complex,
        size: Some(f.size),
        bold: Some(f.bold),
        italic: Some(f.italic),
        underline: Some(f.underline),
        strike: Some(f.strike),
        double_strike: Some(f.double_strike),
        color: Some(f.color),
        highlight: Some(f.highlight),
        position: Some(f.position),
        small_caps: Some(f.small_caps),
        all_caps: Some(f.all_caps),
        hidden: Some(f.hidden),
        outline: Some(f.outline),
        shadow: Some(f.shadow),
        spacing: Some(f.spacing),
        scale: Some(f.scale),
        kerning: Some(f.kerning),
        language: Some(f.language),
    }
}

fn para_props(f: ParaFormat) -> ParaProps {
    ParaProps {
        alignment: Some(f.alignment),
        indent_start: Some(f.indent_start),
        indent_end: Some(f.indent_end),
        indent_first: Some(f.indent_first),
        space_before: Some(f.space_before),
        space_after: Some(f.space_after),
        contextual_spacing: Some(f.contextual_spacing),
        line_spacing: Some(f.line_spacing),
        tabs: Some(f.tabs),
        keep_with_next: Some(f.keep_with_next),
        keep_together: Some(f.keep_together),
        page_break_before: Some(f.page_break_before),
        orphans: Some(f.orphans),
        widows: Some(f.widows),
        hyphenate: Some(f.hyphenate),
        right_to_left: Some(f.right_to_left),
        borders: Some(f.borders),
        shading: Some(f.shading),
        outline_level: Some(f.outline_level),
        drop_cap: f.drop_cap,
    }
}

impl Editor {
    pub fn state(&self) -> State {
        let doc = &self.document;
        let at = |p| crate::nav::sanitize(doc, p);
        let range = Range { anchor: at(&self.selection.anchor), head: at(&self.selection.head) };
        let span = select::span(doc, &range);
        let head = &range.head;
        let mut state = State {
            in_table: head.path.iter().any(|s| matches!(s, Step::Cell { .. })),
            has_selection: !range.is_caret(),
            track_changes: doc.settings.track_changes,
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            ..State::default()
        };
        if let Span::Cells { rows, columns, .. } = &span {
            state.cells = Some((rows.1 - rows.0, columns.1 - columns.0));
        }
        let mut chars: Option<CharProps> = None;
        let mut paras: Option<ParaProps> = None;
        let mut styles: Option<(Option<StyleId>, Option<StyleId>)> = None;
        let mut add_char = |props: CharProps, style: Option<StyleId>, styles: &mut Option<(Option<StyleId>, Option<StyleId>)>| {
            chars = Some(chars.take().map_or_else(|| props.clone(), |c| c.common(&props)));
            if let Some((_, c)) = styles
                && *c != style
            {
                *c = None;
            }
        };
        let mut first = true;
        for (position, bytes) in select::paragraphs(doc, &span) {
            let Some(p) = access::paragraph(doc, &position) else { continue };
            let para = para_props(doc.para_format(p));
            paras = Some(paras.take().map_or_else(|| para.clone(), |x| x.common(&para)));
            let list = doc.list_of(p);
            let runs: Vec<_> = p.runs_with_ranges().filter(|(r, _)| r.start < bytes.end && r.end > bytes.start).collect();
            let char_style = runs.first().and_then(|(_, r)| r.style.clone());
            if first {
                first = false;
                styles = Some((Some(p.style.clone()), char_style.clone()));
                state.list_id = list.map(|l| l.list);
                state.list_level = list.map(|l| l.level);
                state.list = self.kind_of(p);
                state.link = link_at(p, bytes.start);
            } else {
                if let Some((s, _)) = &mut styles
                    && s.as_ref() != Some(&p.style)
                {
                    *s = None;
                }
                state.list_id = state.list_id.filter(|id| list.map(|l| l.list) == Some(*id));
                state.list_level = state.list_level.filter(|n| list.map(|l| l.level) == Some(*n));
                state.list = state.list.filter(|k| self.kind_of(p) == Some(*k));
            }
            if range.is_caret() {
                let format = para::format_at(p, head.offset);
                let run = rt_document::Run { len: 0, style: format.style.clone(), props: format.props };
                let mut props = char_props(if p.text.is_empty() { doc.mark_format(p) } else { doc.char_format(p, &run) });
                if let Some((_, chosen)) = self.pending.as_ref().filter(|(at, _)| at == head) {
                    props.apply(chosen);
                }
                if let Some((_, c)) = &mut styles {
                    *c = format.style.clone();
                }
                add_char(props, format.style, &mut styles);
            } else if runs.is_empty() {
                if p.text.is_empty() {
                    add_char(char_props(doc.mark_format(p)), None, &mut styles);
                }
            } else {
                for (_, run) in runs {
                    add_char(char_props(doc.char_format(p, run)), run.style.clone(), &mut styles);
                }
            }
        }
        state.char = chars.unwrap_or_default();
        state.para = paras.unwrap_or_default();
        (state.style, state.char_style) = styles.unwrap_or_default();
        state
    }

    fn kind_of(&self, p: &Paragraph) -> Option<ListKind> {
        let list = self.document.list_of(p)?;
        match self.document.lists.get(&list.list)?.levels.get(usize::from(list.level))?.marker {
            rt_document::Marker::Bullet(_) => Some(ListKind::Bullets),
            rt_document::Marker::Number { .. } => Some(ListKind::Numbers),
            rt_document::Marker::None => None,
        }
    }
}

fn link_at(p: &Paragraph, at: usize) -> Option<String> {
    p.marks.iter().find_map(|m| match &m.kind {
        MarkKind::Link { url, .. } if m.range.start <= at && at < m.range.end => Some(url.clone()),
        _ => None,
    })
}
