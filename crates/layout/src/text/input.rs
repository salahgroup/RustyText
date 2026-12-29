//! The characters to show, with their format and the place they come from in the paragraph.

use rt_core::{Color, Length};
use rt_document::{Anchor, CharFormat, Document, Drawing, FieldKind, Inline, MarkKind, NoteId, OBJECT, Paragraph, VerticalPosition};
use std::ops::Range;
use std::sync::Arc;

/// Longest run of generated text (field result, list label) kept.
const MAX_GENERATED: usize = 4096;

/// Values the layout computes for a paragraph; two equal values give the same lines.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Values {
    /// Number or bullet of a list, with its format.
    pub label: Option<(String, CharFormat, Length)>,
    /// Text of each field and note reference, in the order of the inlines.
    pub inlines: Vec<Option<String>>,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Obj {
    Tab,
    LineBreak,
    SoftHyphen,
    Drawing(Arc<Drawing>),
    Float(Arc<Drawing>),
    Note(NoteId),
    PageBreak,
    ColumnBreak,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Span {
    pub format: CharFormat,
    /// Size actually drawn, after superscript and small capitals.
    pub size: Length,
    /// Upwards shift of the baseline.
    pub raise: Length,
    /// Size the raise is computed from, for automatic superscript and subscript.
    pub full_size: Length,
    pub link: Option<String>,
    pub inserted: bool,
    pub deleted: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct InChar {
    pub c: char,
    pub src: Range<usize>,
    pub span: usize,
    pub obj: Option<usize>,
}

#[derive(Default)]
pub(crate) struct Input {
    pub chars: Vec<InChar>,
    pub spans: Vec<Span>,
    pub objects: Vec<Obj>,
    /// Characters at the start that belong to the list label.
    pub label_chars: usize,
    printing: bool,
}

impl Input {
    pub(crate) fn build(doc: &Document, p: &Paragraph, values: &Values, show_revisions: bool, printing: bool) -> Self {
        let mut out = Self { printing, ..Self::default() };
        if let Some((label, format, _)) = &values.label {
            let span = out.span(Span::plain(format.clone()));
            for c in label.chars().take(MAX_GENERATED) {
                out.push(c, 0..0, span, None);
            }
            out.label_chars = out.chars.len();
        }
        let mut inline = 0;
        for (range, run) in p.runs_with_ranges() {
            let mut format = doc.char_format(p, run);
            format.spacing = crate::limits::length(format.spacing);
            format.scale = if format.scale.is_finite() { format.scale.clamp(0.01, 10.0) } else { 1.0 };
            let hidden = format.hidden;
            let base = Span::plain(format);
            for (at, part) in split_by_marks(p, range) {
                let marks = p.marks.iter().filter(|m| m.range.start <= at && at < m.range.end);
                let mut span = base.clone();
                for mark in marks {
                    match &mark.kind {
                        MarkKind::Link { url, .. } => span.link = Some(url.clone()),
                        MarkKind::Revision(r) => match r.kind {
                            rt_document::RevisionKind::Insertion => span.inserted = show_revisions,
                            rt_document::RevisionKind::Deletion => span.deleted = true,
                            rt_document::RevisionKind::Format(..) => {}
                        },
                        _ => {}
                    }
                }
                let skip = hidden || (span.deleted && !show_revisions);
                let small_caps = span.format.small_caps;
                let normal = out.span(span.clone());
                let small = if small_caps { out.span(span.small()) } else { normal };
                for (i, c) in part.char_indices() {
                    let src = at + i..at + i + c.len_utf8();
                    if c == OBJECT {
                        let index = inline;
                        inline += 1;
                        if !skip {
                            out.object(p.inlines.get(index), values.inlines.get(index), src, normal);
                        }
                    } else if !skip {
                        out.text_char(c, src, &span.format, normal, small);
                    }
                }
            }
        }
        out
    }

    fn text_char(&mut self, c: char, src: Range<usize>, format: &CharFormat, normal: usize, small: usize) {
        match c {
            '\t' => self.push_object(Obj::Tab, '\t', src, normal),
            '\u{2028}' | '\n' => self.push_object(Obj::LineBreak, '\u{2028}', src, normal),
            '\u{00AD}' => self.push_object(Obj::SoftHyphen, '\u{00AD}', src, normal),
            c if c.is_control() => {}
            c if format.all_caps => c.to_uppercase().for_each(|u| self.push(u, src.clone(), normal, None)),
            c if format.small_caps && c.is_lowercase() => c.to_uppercase().for_each(|u| self.push(u, src.clone(), small, None)),
            c => self.push(c, src, normal, None),
        }
    }

    fn object(&mut self, inline: Option<&Inline>, value: Option<&Option<String>>, src: Range<usize>, span: usize) {
        let generated = value.and_then(|v| v.as_deref());
        match inline {
            Some(Inline::Drawing(d)) => {
                let obj = if d.anchor == Anchor::Inline { Obj::Drawing } else { Obj::Float };
                self.push_object(obj(Arc::new(crate::limits::drawing(d))), OBJECT, src, span);
            }
            Some(Inline::Field(f)) => {
                let span = if self.printing && is_placeholder(&f.kind) { self.unseen(span) } else { span };
                let text = generated.unwrap_or(&f.result);
                // A field with nothing to show keeps a place for the caret.
                let text = if text.is_empty() && !matches!(f.kind, FieldKind::Custom { .. }) { "\u{200B}" } else { text };
                text.chars().take(MAX_GENERATED).for_each(|c| self.push(c, src.clone(), span, None));
            }
            Some(Inline::Note(id)) => {
                let mut format = self.spans.get(span).cloned().unwrap_or_else(|| Span::plain(default_format()));
                format.format.position = VerticalPosition::Superscript;
                let raised = self.span(Span::plain(format.format));
                let object = self.objects.len();
                self.objects.push(Obj::Note(*id));
                for c in generated.unwrap_or("*").chars().take(MAX_GENERATED) {
                    self.push(c, src.clone(), raised, Some(object));
                }
            }
            Some(Inline::PageBreak) => self.push_object(Obj::PageBreak, OBJECT, src, span),
            Some(Inline::ColumnBreak) => self.push_object(Obj::ColumnBreak, OBJECT, src, span),
            Some(Inline::Unknown { fallback, .. }) => {
                fallback.chars().filter(|c| !c.is_control()).take(MAX_GENERATED).for_each(|c| self.push(c, src.clone(), span, None));
            }
            None => {}
        }
    }

    /// The same format with glyphs that take their room without being seen.
    fn unseen(&mut self, span: usize) -> usize {
        let Some(mut unseen) = self.spans.get(span).cloned() else { return span };
        unseen.format.color = Some(Color::TRANSPARENT);
        unseen.format.underline.style = rt_document::UnderlineStyle::None;
        self.span(unseen)
    }

    pub(crate) fn span(&mut self, span: Span) -> usize {
        match self.spans.iter().rposition(|s| *s == span) {
            Some(i) => i,
            None => {
                self.spans.push(span);
                self.spans.len() - 1
            }
        }
    }

    fn push(&mut self, c: char, src: Range<usize>, span: usize, obj: Option<usize>) {
        self.chars.push(InChar { c, src, span, obj });
    }

    fn push_object(&mut self, obj: Obj, c: char, src: Range<usize>, span: usize) {
        self.objects.push(obj);
        self.push(c, src, span, Some(self.objects.len() - 1));
    }
}

/// A field to be filled in, as OpenDocument has them: LibreOffice leaves it off paper.
fn is_placeholder(kind: &FieldKind) -> bool {
    matches!(kind, FieldKind::Custom { code } if code.starts_with("<text:placeholder"))
}

impl Span {
    pub(crate) fn plain(format: CharFormat) -> Self {
        let full = format.size.max(Length::pt(1.0)).min(Length::pt(1638.0));
        // Automatic super and subscript shrink to 58 %; their raise depends on the font and is applied when measured.
        let size = match format.position {
            VerticalPosition::Superscript | VerticalPosition::Subscript => full.scale(0.58),
            VerticalPosition::Custom { scale, .. } => full.scale(scale.clamp(0.05, 4.0)),
            VerticalPosition::Baseline => full,
        };
        let raise = match format.position {
            VerticalPosition::Custom { raise, .. } => full.scale(raise.clamp(-4.0, 4.0)),
            _ => Length::ZERO,
        };
        Self { format, size, raise, full_size: full, link: None, inserted: false, deleted: false }
    }

    fn small(&self) -> Self {
        Self { size: self.size.scale(0.8), ..self.clone() }
    }

    pub(crate) fn color(&self) -> Color {
        self.format.color.unwrap_or(Color::BLACK)
    }
}

pub(crate) fn default_format() -> CharFormat {
    Document::new().mark_format(&Paragraph::default())
}

/// Cuts `range` where a mark begins or ends; gives each part with its start.
fn split_by_marks(p: &Paragraph, range: Range<usize>) -> Vec<(usize, &str)> {
    let mut cuts: Vec<usize> = p
        .marks
        .iter()
        .flat_map(|m| [m.range.start, m.range.end])
        .filter(|&at| at > range.start && at < range.end && p.text.is_char_boundary(at))
        .collect();
    cuts.push(range.start);
    cuts.push(range.end);
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2).filter_map(|w| Some((w[0], p.text.get(w[0]..w[1])?))).collect()
}
