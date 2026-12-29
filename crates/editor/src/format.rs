//! Character and paragraph formatting, styles and the format painter.

use crate::access;
use crate::para;
use crate::select::{self, Span};
use crate::{FormatClip, Op};
use rt_document::{
    Block, CharProps, MarkKind, ParaProps, Paragraph, Position, Range, Revision, RevisionKind, Step, Style, StyleId, StyleKind,
};
use std::ops::Range as Bytes;

impl Op<'_> {
    /// Paragraphs under the selection or the caret, with the selected bytes.
    pub(crate) fn selected(&self) -> Vec<(Position, Bytes<usize>)> {
        select::paragraphs(self.tx.doc, &select::span(self.tx.doc, &self.sel))
    }

    /// Calls `change` once on each selected paragraph.
    pub(crate) fn each_paragraph(&mut self, change: &mut dyn FnMut(&mut Paragraph, Bytes<usize>)) {
        for (at, range) in self.selected() {
            if let Some(p) = self.tx.para_mut(&at) {
                change(p, range);
            }
        }
    }

    /// Changes the direct formatting of the selected characters.
    fn each_run(&mut self, change: &dyn Fn(&mut rt_document::Run)) {
        let revision = self.tx.doc.settings.track_changes.then(|| (self.author.to_owned(), self.date.to_owned()));
        self.each_paragraph(&mut |p, range| {
            if let Some((author, date)) = &revision {
                // Remember what each run looked like before.
                let old: Vec<_> = p.runs_with_ranges().map(|(r, run)| (r, run.props.clone(), run.style.clone())).collect();
                for (r, props, style) in old {
                    let cut = r.start.max(range.start)..r.end.min(range.end);
                    let tracked = p.marks.iter().any(|m| {
                        matches!(&m.kind, MarkKind::Revision(Revision { kind: RevisionKind::Format(..), .. }))
                            && m.range.start <= cut.start
                            && m.range.end >= cut.end
                    });
                    if cut.start < cut.end && !tracked {
                        let kind = RevisionKind::Format(Box::new(props), style);
                        let revision = Revision { kind, author: author.clone(), date: date.clone() };
                        para::add_mark(p, cut, MarkKind::Revision(revision));
                    }
                }
            }
            let whole = range.start == 0 && range.end == p.text.len();
            if whole {
                let mut run = rt_document::Run { len: 0, style: None, props: p.mark.clone() };
                change(&mut run);
                p.mark = run.props;
            }
            para::format_range(p, range, &mut |run| change(run));
        });
    }

    pub(crate) fn format(&mut self, props: &CharProps) {
        if self.sel.is_caret() {
            let mut chosen = self.pending.take().map(|p| p.1).unwrap_or_default();
            chosen.apply(props);
            // In an empty paragraph the choice stays on the paragraph itself.
            if self.current().is_some_and(|p| p.text.is_empty()) {
                let at = self.sel.head.clone();
                if let Some(p) = self.tx.para_mut(&at) {
                    p.mark.apply(props);
                }
            }
            self.pending = Some((self.sel.head.clone(), chosen));
        } else {
            self.each_run(&|run| run.props.apply(props));
        }
    }

    pub(crate) fn paragraph_format(&mut self, props: &ParaProps) {
        self.each_paragraph(&mut |p, _| {
            // Tab stops add up instead of replacing each other.
            let mut tabs = p.props.tabs.take();
            p.props.apply(props);
            if let (Some(old), Some(new)) = (&mut tabs, &props.tabs) {
                old.retain(|t| new.iter().all(|n| n.position != t.position));
                old.extend(new.iter().copied());
                old.sort_by_key(|t| t.position);
                p.props.tabs = tabs;
            }
        });
    }

    pub(crate) fn apply_style(&mut self, id: &StyleId) {
        let Some(kind) = self.tx.doc.styles.styles.get(id).map(|s| s.kind) else { return };
        match kind {
            StyleKind::Paragraph => self.each_paragraph(&mut |p, _| {
                p.style = id.clone();
                // A break asked for by hand is not part of the style.
                p.props = ParaProps { page_break_before: p.props.page_break_before, ..ParaProps::default() };
                // Direct character formatting covering the whole paragraph gives way to the style.
                if p.runs.len() == 1 {
                    p.runs[0].props = CharProps::default();
                }
                p.mark = CharProps::default();
                p.normalize();
            }),
            StyleKind::Character => self.each_run(&|run| run.style = Some(id.clone())),
            StyleKind::Table => self.set_table_style(id),
        }
    }

    pub(crate) fn define_style(&mut self, id: StyleId, mut style: Style) {
        let mut styles = (*self.tx.doc.styles).clone();
        if let Some(old) = styles.styles.get(&id) {
            // The kind of a style in use cannot change.
            style.kind = old.kind;
            style.built_in = old.built_in;
        }
        // A style must not inherit from itself.
        let loops =
            style.based_on.as_ref().is_some_and(|base| *base == id || styles.chain(base).iter().any(|s| s.based_on.as_ref() == Some(&id)));
        if loops {
            style.based_on = None;
        }
        styles.styles.insert(id, style);
        self.tx.styles(styles);
    }

    pub(crate) fn update_style(&mut self, id: &StyleId) {
        let at = self.sel.ordered().0.clone();
        let Some(p) = access::paragraph(self.tx.doc, &at) else { return };
        let Some(mut style) = self.tx.doc.styles.styles.get(id).cloned() else { return };
        let inside = if self.sel.is_caret() { at.offset } else { para::next_grapheme(&p.text, at.offset) };
        let format = para::format_at(p, inside);
        style.char.apply(&format.props);
        let paragraph = style.kind == StyleKind::Paragraph;
        if paragraph {
            style.para.apply(&p.props);
        }
        self.define_style(id.clone(), style);
        // What the style now says no longer needs to be said directly.
        if paragraph {
            if let Some(p) = self.tx.para_mut(&at) {
                p.style = id.clone();
                p.props = ParaProps::default();
                for run in &mut p.runs {
                    run.props = subtract(&run.props, &format.props);
                }
                p.normalize();
            }
        } else {
            self.each_run(&|run| {
                run.style = Some(id.clone());
                run.props = subtract(&run.props, &format.props);
            });
        }
    }

    /// Removes direct formatting; with a caret, that of the paragraph.
    pub(crate) fn clear_formatting(&mut self) {
        let whole = self.sel.is_caret();
        if !whole {
            self.each_run(&|run| {
                run.props = CharProps::default();
                run.style = None;
            });
        }
        self.each_paragraph(&mut |p, range| {
            if whole || (range.start == 0 && range.end == p.text.len()) {
                p.props = ParaProps::default();
                p.mark = CharProps::default();
                if whole {
                    for run in &mut p.runs {
                        run.props = CharProps::default();
                        run.style = None;
                    }
                    p.normalize();
                }
            }
        });
        self.pending = None;
    }

    pub(crate) fn apply_format(&mut self, clip: &FormatClip) {
        let styles = &self.tx.doc.styles.styles;
        let char_style = clip.char_style.clone().filter(|s| styles.contains_key(s));
        let para = clip.para.clone().filter(|(s, _)| styles.contains_key(s));
        // A click without selection paints the word under the caret.
        if self.sel.is_caret()
            && let Some(p) = self.current()
        {
            let word = para::word_at(&p.text, self.sel.head.offset);
            self.sel.anchor.offset = word.start;
            self.sel.head.offset = word.end;
        }
        self.each_run(&|run| {
            run.style = char_style.clone();
            run.props = clip.char.clone();
        });
        if let Some((style, props)) = para {
            self.each_paragraph(&mut |p, _| {
                p.style = style.clone();
                p.props = props.clone();
            });
        }
    }

    pub(crate) fn set_table_style(&mut self, id: &StyleId) {
        let head = self.sel.head.clone();
        let Some(cut) = head.path.iter().rposition(|s| matches!(s, Step::Cell { .. })) else { return };
        if let Some(Block::Table(t)) = self.tx.block_mut(head.story, &head.path[..cut]) {
            t.style = Some(id.clone());
        }
        self.sel = Range::caret(head);
    }
}

/// `props` without what `base` already says.
fn subtract(props: &CharProps, base: &CharProps) -> CharProps {
    let mut common = props.common(base);
    let mut out = props.clone();
    macro_rules! drop_same {
        ($($field:ident),*) => { $( if common.$field.take().is_some() { out.$field = None; } )* };
    }
    drop_same!(font, font_asian, font_complex, size, bold, italic, underline, strike, double_strike, color, highlight);
    drop_same!(position, small_caps, all_caps, hidden, outline, shadow, spacing, scale, kerning, language);
    out
}

impl crate::Editor {
    /// Picks up the formatting at the selection, for the format painter.
    pub fn format_clip(&self) -> Option<FormatClip> {
        let at = crate::nav::sanitize(&self.document, self.selection.ordered().0);
        let p = access::paragraph(&self.document, &at)?;
        let inside = if self.selection.is_caret() { at.offset } else { para::next_grapheme(&p.text, at.offset) };
        let format = para::format_at(p, inside);
        let span = select::span(&self.document, &self.selection);
        let several = !matches!(span, Span::Text { from, to, .. } if from.block == to.block);
        let whole = at.offset == 0 && self.selection.ordered().1.offset == p.text.len();
        let para = (self.selection.is_caret() || several || whole).then(|| (p.style.clone(), p.props.clone()));
        Some(FormatClip { char_style: format.style, char: format.props, para })
    }
}
