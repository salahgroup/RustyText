use crate::{CharProps, CommentId, Drawing, ListRef, NoteId, ParaProps, Revision, StyleId};
use rt_core::NodeId;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Placeholder in [`Paragraph::text`] for each entry of [`Paragraph::inlines`], in order.
pub const OBJECT: char = '\u{FFFC}';

/// `text` holds the characters; `\t` is a tab, `\u{2028}` a line break, `\u{00AD}` a soft hyphen, [`OBJECT`] an inline.
///
/// Invariants: the lengths of `runs` add up to `text.len()` and fall on character boundaries, no run is empty,
/// two neighbouring runs differ, and there is one [`OBJECT`] per inline. [`Paragraph::normalize`] restores the
/// first three. Offsets are always UTF-8 byte offsets.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Paragraph {
    pub id: NodeId,
    pub style: StyleId,
    /// Direct formatting, on top of the style.
    pub props: ParaProps,
    pub list: Option<ListRef>,
    pub text: String,
    pub runs: Vec<Run>,
    /// Format of the paragraph mark: used for an empty paragraph and for its number.
    pub mark: CharProps,
    /// Tracked insertion or deletion of the paragraph mark, which splits or joins paragraphs.
    pub mark_revision: Option<Revision>,
    pub inlines: Vec<Inline>,
    pub marks: Vec<Mark>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Run {
    /// Length in bytes.
    pub len: usize,
    pub style: Option<StyleId>,
    pub props: CharProps,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Inline {
    Drawing(Box<Drawing>),
    Field(Field),
    Note(NoteId),
    PageBreak,
    ColumnBreak,
    /// Kept so that saving does not lose what RustyText cannot show yet.
    Unknown {
        format: String,
        xml: String,
        fallback: String,
    },
}

/// `result` is the last known value, shown when the layout cannot compute it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Field {
    pub kind: FieldKind,
    pub result: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum FieldKind {
    PageNumber {
        format: Option<crate::NumberFormat>,
        offset: i32,
    },
    PageCount,
    /// `format` uses OOXML picture letters, such as `dd/MM/yyyy`. A fixed date never changes.
    Date {
        format: String,
        fixed: bool,
    },
    Time {
        format: String,
        fixed: bool,
    },
    Author,
    Title,
    Subject,
    FileName {
        with_path: bool,
    },
    /// Chapter text of the nearest heading of this level.
    Chapter {
        level: u8,
    },
    /// Refers to a bookmark; `page` asks for its page number instead of its text.
    Reference {
        bookmark: String,
        page: bool,
    },
    /// Caption counter, such as "Figure 3".
    Sequence {
        name: String,
        format: crate::NumberFormat,
    },
    Custom {
        code: String,
    },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Mark {
    pub range: Range<usize>,
    pub kind: MarkKind,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum MarkKind {
    Link {
        url: String,
        title: String,
    },
    /// May be empty: a bookmark can be a point.
    Bookmark {
        name: String,
    },
    Comment(CommentId),
    Revision(Revision),
}

impl Default for Paragraph {
    fn default() -> Self {
        Self::new("")
    }
}

impl Paragraph {
    pub fn new(text: &str) -> Self {
        let runs = if text.is_empty() { Vec::new() } else { vec![Run { len: text.len(), style: None, props: CharProps::default() }] };
        Self {
            id: NodeId::new(),
            style: StyleId::normal(),
            props: ParaProps::default(),
            list: None,
            text: text.to_owned(),
            runs,
            mark: CharProps::default(),
            mark_revision: None,
            inlines: Vec::new(),
            marks: Vec::new(),
        }
    }

    pub fn styled(text: &str, style: impl Into<StyleId>) -> Self {
        Self { style: style.into(), ..Self::new(text) }
    }

    /// Each run with its byte range.
    pub fn runs_with_ranges(&self) -> impl Iterator<Item = (Range<usize>, &Run)> {
        self.runs.iter().scan(0, |at, run| {
            let start = *at;
            *at += run.len;
            Some((start..*at, run))
        })
    }

    /// Index in `inlines` of the object at byte `offset`, if there is one.
    pub fn inline_index(&self, offset: usize) -> Option<usize> {
        self.text.get(offset..)?.starts_with(OBJECT).then(|| self.text[..offset].matches(OBJECT).count())
    }

    /// Drops empty runs, merges equal neighbours and makes the lengths match the text.
    pub fn normalize(&mut self) {
        let mut left = self.text.len();
        let mut out: Vec<Run> = Vec::with_capacity(self.runs.len());
        for mut run in std::mem::take(&mut self.runs) {
            run.len = run.len.min(left);
            while !self.text.is_char_boundary(self.text.len() - left + run.len) {
                run.len += 1
            }
            left -= run.len;
            match out.last_mut() {
                _ if run.len == 0 => {}
                Some(last) if last.style == run.style && last.props == run.props => last.len += run.len,
                _ => out.push(run),
            }
        }
        if left > 0 {
            match out.last_mut() {
                Some(last) => last.len += left,
                None => out.push(Run { len: left, style: None, props: CharProps::default() }),
            }
        }
        self.runs = out;
        let end = self.text.len();
        for mark in &mut self.marks {
            mark.range = mark.range.start.min(end)..mark.range.end.min(end)
        }
    }

    /// Text without objects; fields give their last result.
    pub fn plain_text(&self) -> String {
        let mut inlines = self.inlines.iter();
        let mut out = String::with_capacity(self.text.len());
        for c in self.text.chars() {
            match c {
                OBJECT => match inlines.next() {
                    Some(Inline::Field(f)) => out.push_str(&f.result),
                    Some(Inline::Unknown { fallback, .. }) => out.push_str(fallback),
                    _ => {}
                },
                '\u{2028}' => out.push('\n'),
                '\u{00AD}' => {}
                c => out.push(c),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(len: usize, bold: bool) -> Run {
        Run { len, style: None, props: CharProps { bold: Some(bold), ..CharProps::default() } }
    }

    #[test]
    fn normalize_repairs_runs() {
        let mut p = Paragraph { runs: vec![run(1, true), run(0, false), run(1, true), run(99, false)], ..Paragraph::new("été gris") };
        p.normalize();
        assert_eq!(p.runs.iter().map(|r| r.len).sum::<usize>(), p.text.len());
        assert!(p.runs_with_ranges().all(|(r, _)| p.text.is_char_boundary(r.start) && p.text.is_char_boundary(r.end)));
        assert_eq!(p.runs.len(), 2);
    }

    #[test]
    fn objects_are_found_by_offset() {
        let page = || Inline::Field(Field { kind: FieldKind::PageCount, result: "7".into() });
        let p = Paragraph { inlines: vec![Inline::PageBreak, page()], ..Paragraph::new("a\u{FFFC}é\u{FFFC}") };
        assert_eq!((p.inline_index(0), p.inline_index(1), p.inline_index(6)), (None, Some(0), Some(1)));
        assert_eq!(p.plain_text(), "aé7");
    }
}
