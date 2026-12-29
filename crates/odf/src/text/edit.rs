//! Cutting and joining paragraphs, for tracked deletions and for breaks OpenDocument has no place for.

use rt_document::{Mark, OBJECT, Paragraph};
use std::ops::Range;

/// Appends the content of `from` to `to`, keeping the format of `to`.
pub fn append(to: &mut Paragraph, from: Paragraph) {
    let at = to.text.len();
    to.text.push_str(&from.text);
    to.runs.extend(from.runs);
    to.inlines.extend(from.inlines);
    to.marks.extend(from.marks.into_iter().map(|m| Mark { range: m.range.start + at..m.range.end + at, kind: m.kind }));
}

/// The part of `p` between two byte offsets, with the same paragraph format.
/// Ranges are clipped; a point mark stays on one side of a cut only.
pub fn slice(p: &Paragraph, part: Range<usize>) -> Paragraph {
    let text = p.text.get(part.clone()).unwrap_or_default();
    let skipped = p.text.get(..part.start).map_or(0, |t| t.matches(OBJECT).count());
    let runs = p
        .runs_with_ranges()
        .filter_map(|(range, run)| {
            let len = range.end.min(part.end).saturating_sub(range.start.max(part.start));
            (len > 0).then(|| rt_document::Run { len, ..run.clone() })
        })
        .collect();
    let end = p.text.len();
    let marks = p
        .marks
        .iter()
        .filter(|m| {
            if m.range.is_empty() {
                let at = m.range.start;
                at >= part.start && (at < part.end || (at == end && part.end == end) || (at == part.end && part.start == 0))
            } else {
                m.range.start < part.end && m.range.end > part.start
            }
        })
        .map(|m| Mark {
            range: m.range.start.clamp(part.start, part.end) - part.start..m.range.end.clamp(part.start, part.end) - part.start,
            kind: m.kind.clone(),
        })
        .collect();
    Paragraph {
        style: p.style.clone(),
        props: p.props.clone(),
        list: p.list,
        mark: p.mark.clone(),
        text: text.into(),
        runs,
        inlines: p.inlines.iter().skip(skipped).take(text.matches(OBJECT).count()).cloned().collect(),
        marks,
        ..Paragraph::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rt_document::Inline;

    #[test]
    fn slices_join_back() {
        let p = Paragraph { inlines: vec![Inline::PageBreak, Inline::ColumnBreak], ..Paragraph::new("ab\u{FFFC}é\u{FFFC}z") };
        let mut a = slice(&p, 0..5);
        let b = slice(&p, 5..p.text.len());
        assert_eq!((a.inlines.len(), b.inlines.len()), (1, 1));
        append(&mut a, b);
        a.normalize();
        assert_eq!((a.text, a.inlines, a.runs), (p.text, p.inlines, p.runs));
    }
}
