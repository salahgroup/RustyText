//! Operations on one paragraph that keep its runs, objects and marks consistent.

use rt_core::NodeId;
use rt_document::{CharProps, Inline, Mark, MarkKind, OBJECT, Paragraph, Run, StyleId};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Character style and direct formatting of a stretch of text.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Format {
    pub style: Option<StyleId>,
    pub props: CharProps,
}

/// Largest offset not above `at` that falls on a character.
pub(crate) fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Start of the visible character before `at`. Objects are always characters of their own.
pub(crate) fn prev_grapheme(text: &str, at: usize) -> usize {
    let head = &text[..floor(text, at)];
    let base = head.rfind(OBJECT).map_or(0, |i| i + OBJECT.len_utf8());
    if base == head.len() {
        return head.len().saturating_sub(OBJECT.len_utf8());
    }
    base + head[base..].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
}

pub(crate) fn next_grapheme(text: &str, at: usize) -> usize {
    let at = floor(text, at);
    let tail = &text[at..];
    if tail.starts_with(OBJECT) {
        return at + OBJECT.len_utf8();
    }
    let part = &tail[..tail.find(OBJECT).unwrap_or(tail.len())];
    at + part.graphemes(true).next().map_or(0, str::len)
}

/// `at` moved back to the start of the visible character it cuts.
pub(crate) fn snap(text: &str, at: usize) -> usize {
    let at = floor(text, at);
    if at == 0 || at == text.len() {
        return at;
    }
    let start = prev_grapheme(text, at);
    if next_grapheme(text, start) == at { at } else { start }
}

fn blank(segment: &str) -> bool {
    segment.chars().all(char::is_whitespace)
}

/// Start of the word before `at`, spaces after it included.
pub(crate) fn prev_word(text: &str, at: usize) -> usize {
    let head = &text[..floor(text, at)];
    let mut words = head.split_word_bound_indices().rev().skip_while(|(_, w)| blank(w));
    words.next().map_or(0, |(i, _)| i)
}

/// Start of the word after `at`, or the end of the text.
pub(crate) fn next_word(text: &str, at: usize) -> usize {
    let at = floor(text, at);
    text[at..].split_word_bound_indices().skip(1).find(|(_, w)| !blank(w)).map_or(text.len(), |(i, _)| at + i)
}

/// Extent of the word, or run of spaces, around `at`.
pub(crate) fn word_at(text: &str, at: usize) -> Range<usize> {
    let mut last = 0..0;
    for (i, w) in text.split_word_bound_indices() {
        last = i..i + w.len();
        if at < last.end {
            break;
        }
    }
    last
}

fn objects_before(p: &Paragraph, at: usize) -> usize {
    p.text.get(..at).map_or(0, |t| t.matches(OBJECT).count())
}

/// Splits the run holding `at` and returns the index of the run starting there.
pub(crate) fn split_run(p: &mut Paragraph, at: usize) -> usize {
    let mut start = 0;
    for i in 0..p.runs.len() {
        let len = p.runs[i].len;
        if at <= start {
            return i;
        }
        if at < start + len {
            let mut tail = p.runs[i].clone();
            tail.len = start + len - at;
            p.runs[i].len = at - start;
            p.runs.insert(i + 1, tail);
            return i + 1;
        }
        start += len;
    }
    p.runs.len()
}

/// Calls `change` on the runs covering `range`, then merges equal neighbours.
pub(crate) fn format_range(p: &mut Paragraph, range: Range<usize>, change: &mut dyn FnMut(&mut Run)) {
    let start = floor(&p.text, range.start);
    let end = floor(&p.text, range.end.max(start));
    if start == end {
        return;
    }
    let first = split_run(p, start);
    let last = split_run(p, end);
    p.runs.iter_mut().take(last).skip(first).for_each(change);
    p.normalize();
}

/// Format that text typed at `at` takes: that of the character before it.
pub(crate) fn format_at(p: &Paragraph, at: usize) -> Format {
    let found = p.runs_with_ranges().find(|(r, _)| at > r.start && at <= r.end).or_else(|| p.runs_with_ranges().next());
    let Some((_, run)) = found else { return Format { style: None, props: p.mark.clone() } };
    let mut format = Format { style: run.style.clone(), props: run.props.clone() };
    let in_link = p.marks.iter().any(|m| matches!(m.kind, MarkKind::Link { .. }) && m.range.start < at && at < m.range.end);
    if format.style.as_ref().is_some_and(|s| (s.0 == "Hyperlink" && !in_link) || s.0.ends_with("Reference")) {
        format.style = None;
    }
    format
}

/// Inserts plain characters, or one [`OBJECT`] with its inline.
fn insert_raw(p: &mut Paragraph, at: usize, text: &str, format: &Format) {
    if text.is_empty() {
        return;
    }
    let index = split_run(p, at);
    p.text.insert_str(at, text);
    p.runs.insert(index, Run { len: text.len(), style: format.style.clone(), props: format.props.clone() });
    let n = text.len();
    for m in &mut p.marks {
        // A mark grows when typing inside it, not at its edges.
        if m.range.start >= at {
            m.range.start += n;
            m.range.end += n;
        } else if m.range.end > at {
            m.range.end += n;
        }
    }
    p.normalize();
}

/// Inserts text holding no object.
pub(crate) fn insert_text(p: &mut Paragraph, at: usize, text: &str, format: &Format) {
    insert_raw(p, floor(&p.text, at), text, format);
}

pub(crate) fn insert_inline(p: &mut Paragraph, at: usize, inline: Inline, format: &Format) {
    let at = floor(&p.text, at);
    let index = objects_before(p, at).min(p.inlines.len());
    p.inlines.insert(index, inline);
    insert_raw(p, at, "\u{FFFC}", format);
}

/// Removes a range and returns the objects it held.
pub(crate) fn delete(p: &mut Paragraph, range: Range<usize>) -> Vec<Inline> {
    let start = floor(&p.text, range.start);
    let end = floor(&p.text, range.end.max(start));
    if start == end {
        return Vec::new();
    }
    let first = objects_before(p, start).min(p.inlines.len());
    let count = p.text[start..end].matches(OBJECT).count();
    let removed: Vec<Inline> = p.inlines.drain(first..(first + count).min(p.inlines.len())).collect();
    if start == 0 && end == p.text.len() {
        // Typing after erasing everything keeps the format of what was there.
        if let Some(run) = p.runs.first() {
            p.mark = run.props.clone();
        }
    }
    let a = split_run(p, start);
    let b = split_run(p, end);
    p.runs.drain(a..b);
    p.text.replace_range(start..end, "");
    let map = |x: usize| {
        if x <= start {
            x
        } else if x >= end {
            x - (end - start)
        } else {
            start
        }
    };
    p.marks.retain_mut(|m| {
        let was_point = m.range.is_empty();
        m.range = map(m.range.start)..map(m.range.end);
        was_point || !m.range.is_empty()
    });
    p.normalize();
    removed
}

/// A copy of the paragraph holding only `range`.
pub(crate) fn slice(p: &Paragraph, range: Range<usize>) -> Paragraph {
    let mut out = p.clone();
    let end = floor(&out.text, range.end);
    let start = range.start;
    // A point mark at a cut belongs to the part before it only.
    out.marks.retain(|m| !m.range.is_empty() || (m.range.start <= end && (m.range.start > start || start == 0)));
    delete(&mut out, end..p.text.len());
    delete(&mut out, 0..range.start.min(end));
    out.id = NodeId::new();
    out
}

fn push_mark(marks: &mut Vec<Mark>, mark: Mark) {
    match marks.iter_mut().find(|m| m.kind == mark.kind && m.range.end >= mark.range.start && m.range.start <= mark.range.end) {
        Some(m) => m.range = m.range.start.min(mark.range.start)..m.range.end.max(mark.range.end),
        None => marks.push(mark),
    }
}

/// Puts the content of `tail` at the end of `p`, keeping the properties of `p`.
pub(crate) fn append(p: &mut Paragraph, tail: &Paragraph) {
    let n = p.text.len();
    p.text.push_str(&tail.text);
    p.runs.extend(tail.runs.iter().cloned());
    p.inlines.extend(tail.inlines.iter().cloned());
    for m in &tail.marks {
        push_mark(&mut p.marks, Mark { range: m.range.start + n..m.range.end + n, kind: m.kind.clone() });
    }
    p.normalize();
}

/// Cuts the paragraph in two at `at`; `p` keeps the head and the tail is returned.
pub(crate) fn split(p: &mut Paragraph, at: usize) -> Paragraph {
    let at = floor(&p.text, at);
    let tail = slice(p, at..p.text.len());
    let end = p.text.len();
    delete(p, at..end);
    tail
}

/// Adds a mark over `range`, merging it with an equal one it touches.
pub(crate) fn add_mark(p: &mut Paragraph, range: Range<usize>, kind: MarkKind) {
    let start = floor(&p.text, range.start);
    let range = start..floor(&p.text, range.end.max(start));
    push_mark(&mut p.marks, Mark { range, kind });
}

/// Cuts `range` out of every mark accepted by `which`.
pub(crate) fn remove_marks(p: &mut Paragraph, range: Range<usize>, which: &dyn Fn(&MarkKind) -> bool) {
    let mut out = Vec::with_capacity(p.marks.len());
    for m in p.marks.drain(..) {
        if !which(&m.kind) || m.range.end <= range.start || m.range.start >= range.end {
            out.push(m);
            continue;
        }
        if m.range.start < range.start {
            out.push(Mark { range: m.range.start..range.start, kind: m.kind.clone() });
        }
        if m.range.end > range.end {
            out.push(Mark { range: range.end..m.range.end, kind: m.kind });
        }
    }
    p.marks = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphemes_and_words() {
        let t = "e\u{301}👩‍👩‍👧\u{FFFC}\u{301}";
        let family = "e\u{301}".len();
        assert_eq!(next_grapheme(t, 0), family);
        assert_eq!(prev_grapheme(t, t.find(OBJECT).unwrap_or(0)), family);
        assert_eq!(next_grapheme(t, t.find(OBJECT).unwrap_or(0)), t.len() - 2);
        assert_eq!(snap(t, family + 4), family);
        let s = "Un mot, deux";
        assert_eq!((prev_word(s, s.len()), prev_word(s, 8), next_word(s, 0), next_word(s, 3)), (8, 6, 3, 6));
        assert_eq!(word_at(s, 4), 3..6);
    }

    #[test]
    fn marks_follow_the_text() {
        let mut p = Paragraph::new("abcdef");
        add_mark(&mut p, 2..4, MarkKind::Bookmark { name: "b".into() });
        insert_text(&mut p, 3, "xx", &Format::default());
        assert_eq!(p.marks[0].range, 2..6);
        insert_text(&mut p, 2, "y", &Format::default());
        assert_eq!(p.marks[0].range, 3..7);
        let tail = split(&mut p, 5);
        append(&mut p, &tail);
        assert_eq!((p.marks.len(), p.marks[0].range.clone()), (1, 3..7));
        let all = 0..p.text.len();
        delete(&mut p, all);
        assert!(p.runs.is_empty() && p.marks.is_empty());
    }
}
