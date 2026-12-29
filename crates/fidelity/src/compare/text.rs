use crate::extract::Word;
use similar::{Algorithm, DiffOp, capture_diff_slices};
use std::collections::HashMap;

/// Offset in points still counted as exact.
const EXACT: f64 = 0.25;
/// Offset beyond [`EXACT`] that halves the worth of a word.
const HALF: f64 = 2.0;

/// What the words say about two renderings.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextMeasure {
    /// Same words in the same order.
    pub text: f64,
    /// Share of the words that sit on a line made of exactly the same words.
    pub lines: f64,
    /// Words at the same place on the same page.
    pub position: f64,
    /// Words missing plus words invented.
    pub lost: usize,
}

struct Placed<'a> {
    page: usize,
    word: &'a Word,
}

fn flatten(pages: &[Vec<Word>]) -> Vec<Placed<'_>> {
    pages.iter().enumerate().flat_map(|(page, words)| words.iter().map(move |word| Placed { page, word })).collect()
}

/// Compares the words page by page. `None` when neither side has any word.
pub fn compare_words(reference: &[Vec<Word>], candidate: &[Vec<Word>]) -> Option<TextMeasure> {
    let (left, right) = (flatten(reference), flatten(candidate));
    let longest = left.len().max(right.len());
    if longest == 0 {
        return None;
    }
    let texts = |side: &[Placed<'_>]| side.iter().map(|p| p.word.text.clone()).collect::<Vec<_>>();
    let mut same = 0;
    let mut placed = 0.0;
    for op in capture_diff_slices(Algorithm::Myers, &texts(&left), &texts(&right)) {
        let DiffOp::Equal { old_index, new_index, len } = op else { continue };
        same += len;
        for (a, b) in left.iter().skip(old_index).zip(right.iter().skip(new_index)).take(len) {
            placed += closeness(a, b);
        }
    }
    Some(TextMeasure {
        text: 2.0 * same as f64 / (left.len() + right.len()) as f64,
        lines: same_lines(&left, &right) as f64 / longest as f64,
        position: placed / longest as f64,
        lost: left.len() + right.len() - 2 * same,
    })
}

fn closeness(a: &Placed<'_>, b: &Placed<'_>) -> f64 {
    if a.page != b.page {
        return 0.0;
    }
    // The right edge betrays a wrong font or size that keeps the same origin. The top edge only repeats the ascent
    // each PDF declares for its fonts, not where the ink is, so the bottom edge alone gives the vertical place.
    let offset = [a.word.x_min - b.word.x_min, a.word.x_max - b.word.x_max, a.word.y_max - b.word.y_max]
        .into_iter()
        .fold(0.0_f64, |worst, d| worst.max(d.abs()));
    1.0 / (1.0 + ((offset - EXACT).max(0.0) / HALF).powi(2))
}

fn lines(side: &[Placed<'_>]) -> Vec<(String, usize)> {
    side.chunk_by(|a, b| a.page == b.page && a.word.line == b.word.line)
        .map(|line| (line.iter().map(|p| p.word.text.as_str()).collect::<Vec<_>>().join(" "), line.len()))
        .collect()
}

/// Number of words on lines found on both sides.
fn same_lines(left: &[Placed<'_>], right: &[Placed<'_>]) -> usize {
    let mut available: HashMap<String, usize> = HashMap::new();
    for (line, _) in lines(right) {
        *available.entry(line).or_default() += 1;
    }
    lines(left)
        .into_iter()
        .filter_map(|(line, words)| {
            let count = available.get_mut(&line).filter(|count| **count > 0)?;
            *count -= 1;
            Some(words)
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of words, 12 points apart, each word 20 points wide.
    fn page(lines: &[&str]) -> Vec<Word> {
        let word = |line: usize, column: usize, text: &str| {
            let (x, y) = (50.0 + 25.0 * column as f64, 50.0 + 12.0 * line as f64);
            Word { text: text.into(), x_min: x, y_min: y, x_max: x + 20.0, y_max: y + 10.0, line }
        };
        lines.iter().enumerate().flat_map(|(l, t)| t.split(' ').enumerate().map(move |(c, t)| word(l, c, t))).collect()
    }

    fn measure(a: &[&str], b: &[&str]) -> TextMeasure {
        compare_words(&[page(a)], &[page(b)]).unwrap_or(TextMeasure { text: -1.0, lines: -1.0, position: -1.0, lost: 0 })
    }

    const BASE: [&str; 3] = ["un deux trois quatre", "cinq six sept huit", "neuf dix onze douze"];

    #[test]
    fn identical_words_are_perfect() {
        assert_eq!(measure(&BASE, &BASE), TextMeasure { text: 1.0, lines: 1.0, position: 1.0, lost: 0 });
        assert_eq!(compare_words(&[vec![]], &[vec![]]), None);
    }

    #[test]
    fn a_missing_word_costs_on_all_three() {
        let m = measure(&BASE, &["un deux trois quatre", "cinq sept huit", "neuf dix onze douze"]);
        assert!(m.text < 0.97 && m.lines < 0.7 && m.position < 0.9 && m.lost == 1, "{m:?}");
    }

    #[test]
    fn another_line_break_costs_on_lines() {
        let m = measure(&BASE, &["un deux trois", "quatre cinq six sept huit", "neuf dix onze douze"]);
        assert!(m.text == 1.0 && m.lines < 0.4, "{m:?}");
    }

    #[test]
    fn a_two_point_shift_costs_on_position() {
        let mut moved = page(&BASE);
        for w in &mut moved {
            w.x_min += 2.0;
            w.x_max += 2.0;
        }
        let m = compare_words(&[page(&BASE)], &[moved]).map(|m| m.position);
        assert!(m.is_some_and(|p| p > 0.4 && p < 0.7), "{m:?}");
    }

    #[test]
    fn a_vertical_shift_costs_but_a_declared_ascent_does_not() {
        let shifted = |top: f64, bottom: f64| {
            let mut moved = page(&BASE);
            moved.iter_mut().for_each(|w| (w.y_min, w.y_max) = (w.y_min + top, w.y_max + bottom));
            compare_words(&[page(&BASE)], &[moved]).map(|m| m.position)
        };
        assert_eq!(shifted(2.4, 0.0), Some(1.0));
        assert!(shifted(2.0, 2.0).is_some_and(|p| p < 0.7));
    }

    #[test]
    fn the_wrong_page_is_the_wrong_place() {
        let m = compare_words(&[page(&BASE), vec![]], &[vec![], page(&BASE)]);
        assert_eq!(m.map(|m| (m.text, m.position)), Some((1.0, 0.0)));
    }
}
