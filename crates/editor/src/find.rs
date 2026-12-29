//! Find and replace, paragraph by paragraph, in every story.

use crate::access;
use crate::para;
use crate::{Editor, Op};
use regex::{Regex, RegexBuilder};
use rt_document::{Document, Mark, MarkKind, OBJECT, Paragraph, Position, Range, RevisionKind};
use std::cmp::Ordering;

/// Largest number of matches handled at once.
const MAX_MATCHES: usize = 100_000;
/// Longest text one replacement can produce.
const MAX_REPLACEMENT: usize = 64 << 10;

/// What to search for.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Query {
    pub pattern: String,
    /// `pattern` is a regular expression, and the replacement may use `$1`.
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
}

impl Query {
    fn compile(&self) -> Result<Regex, String> {
        if self.pattern.is_empty() {
            return Err("empty search".into());
        }
        let mut pattern = if self.regex { self.pattern.clone() } else { regex::escape(&self.pattern) };
        if self.whole_word {
            pattern = format!(r"\b{{start-half}}(?:{pattern})\b{{end-half}}");
        }
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .size_limit(4 << 20)
            .nest_limit(64)
            .build()
            .map_err(|e| e.to_string())
    }
}

/// Matches of a paragraph that can be replaced: not empty, holding no object and no deleted text.
fn matches<'a>(p: &'a Paragraph, regex: &'a Regex) -> impl Iterator<Item = regex::Captures<'a>> {
    regex.captures_iter(&p.text).filter(|c| {
        let m = c.get_match();
        let deleted = p.marks.iter().any(|mark| {
            matches!(&mark.kind, MarkKind::Revision(r) if r.kind == RevisionKind::Deletion)
                && mark.range.start < m.end()
                && mark.range.end > m.start()
        });
        !m.is_empty() && !m.as_str().contains(OBJECT) && !deleted
    })
}

fn find_all(doc: &Document, regex: &Regex) -> Vec<Range> {
    let found = access::all_paragraphs(doc).into_iter().flat_map(|(at, p)| {
        matches(p, regex)
            .map(|c| {
                let m = c.get_match();
                Range { anchor: Position { offset: m.start(), ..at.clone() }, head: Position { offset: m.end(), ..at.clone() } }
            })
            .collect::<Vec<_>>()
    });
    found.take(MAX_MATCHES).collect()
}

/// The first match at or after `from`, going back to the top when there is none.
fn next_match(matches: &[Range], from: &Position) -> Option<Range> {
    let after = matches.iter().find(|m| m.anchor.compare(from) != Some(Ordering::Less) && m.anchor.story == from.story);
    // Matches are listed story by story, so the next story follows the current one.
    let later = || {
        let last = matches.iter().rposition(|m| m.anchor.story == from.story)?;
        matches.get(last + 1)
    };
    after.or_else(later).or_else(|| matches.first()).cloned()
}

fn replacement(captures: &regex::Captures, query: &Query, with: &str) -> String {
    let mut out = String::new();
    if query.regex {
        captures.expand(with, &mut out);
    } else {
        out.push_str(with);
    }
    out.retain(|c| c != OBJECT && (c == '\t' || !c.is_control()));
    out.truncate(para::floor(&out, MAX_REPLACEMENT));
    out
}

/// Replaces a range, keeping the format of its first character and the marks around it.
fn replace_in(p: &mut Paragraph, range: std::ops::Range<usize>, new: &str) {
    let format = para::format_at(p, para::next_grapheme(&p.text, range.start));
    let around = |m: &Mark| m.range.start <= range.start && m.range.end >= range.end;
    let kept: Vec<Mark> = p.marks.iter().filter(|m| around(m)).cloned().collect();
    p.marks.retain(|m| !around(m));
    para::delete(p, range.clone());
    para::insert_text(p, range.start, new, &format);
    p.marks.extend(kept.into_iter().map(|mut m| {
        m.range.end = m.range.end - range.len() + new.len();
        m
    }));
}

impl Op<'_> {
    /// Replaces the matches of one paragraph accepted by `which`, last first so that offsets hold.
    fn replace_matches(&mut self, at: &Position, regex: &Regex, query: &Query, with: &str, which: Option<usize>) -> usize {
        let Some(p) = access::paragraph(self.tx.doc, at) else { return 0 };
        let found: Vec<(std::ops::Range<usize>, String)> = matches(p, regex)
            .filter(|c| which.is_none_or(|start| c.get_match().start() == start))
            .take(MAX_MATCHES)
            .map(|c| (c.get_match().range(), replacement(&c, query, with)))
            .collect();
        let tracked = self.tx.doc.settings.track_changes;
        let (insertion, deletion) = (self.insertion(), self.deletion());
        let Some(p) = (!found.is_empty()).then(|| self.tx.para_mut(at)).flatten() else { return 0 };
        let mut end = 0;
        for (range, new) in found.into_iter().rev() {
            if tracked {
                let format = para::format_at(p, para::next_grapheme(&p.text, range.start));
                para::insert_text(p, range.end, &new, &format);
                let added = range.end..range.end + new.len();
                crate::revisions::mark_inserted(p, added.clone(), Some(insertion.clone()));
                para::add_mark(p, range, MarkKind::Revision(deletion.clone()));
                end = end.max(added.end);
            } else {
                end = range.start + new.len();
                replace_in(p, range, &new);
            }
        }
        end
    }

    pub(crate) fn replace(&mut self, query: &Query, with: &str) {
        let Ok(regex) = query.compile() else { return };
        let (start, end) = self.sel.ordered();
        let (start, end) = (start.clone(), end.clone());
        let is_match = access::paragraph(self.tx.doc, &start)
            .is_some_and(|p| matches(p, &regex).any(|c| c.get_match().range() == (start.offset..end.offset)));
        let mut from = end.clone();
        if is_match && start.path == end.path {
            from.offset = self.replace_matches(&start, &regex, query, with, Some(start.offset));
            self.sel = Range::caret(from.clone());
        }
        if let Some(next) = next_match(&find_all(self.tx.doc, &regex), &from) {
            self.sel = next;
        }
    }

    pub(crate) fn replace_all(&mut self, query: &Query, with: &str) {
        let Ok(regex) = query.compile() else { return };
        let holders: Vec<Position> = access::all_paragraphs(self.tx.doc)
            .into_iter()
            .filter(|(_, p)| matches(p, &regex).next().is_some())
            .map(|(at, _)| at)
            .collect();
        for at in holders {
            self.replace_matches(&at, &regex, query, with, None);
        }
        self.sel = Range::caret(self.sel.head.clone());
    }
}

impl Editor {
    /// Every match in the document, story by story; the error describes a bad expression.
    pub fn find_all(&self, query: &Query) -> Result<Vec<Range>, String> {
        Ok(find_all(&self.document, &query.compile()?))
    }

    /// Selects the next match after the selection; false when there is none.
    pub fn find_next(&mut self, query: &Query) -> Result<bool, String> {
        let found = self.find_all(query)?;
        let from = self.selection.ordered().1.clone();
        let next = next_match(&found, &from);
        let any = next.is_some();
        if let Some(next) = next {
            self.select(next);
        }
        Ok(any)
    }
}
