use super::{Language, LazyLock, Locale, inflate, locale, normalize};
use aho_corasick::{AhoCorasick, AhoCorasickKind};
use unicode_segmentation::UnicodeSegmentation;

struct Patterns {
    matcher: AhoCorasick,
    weights: Vec<Vec<(usize, u8)>>,
}

fn parse(data: &[u8]) -> Option<Patterns> {
    let mut keys = vec![];
    let mut weights = vec![];
    for line in inflate(data)?.lines().filter(|s| !s.is_empty() && !s.starts_with(char::is_uppercase)) {
        let mut key = String::new();
        let mut positions = vec![];
        for c in line.chars() {
            if let Some(value) = c.to_digit(10) { positions.push((key.len(), value as u8)) } else { key.push(c) }
        }
        if !key.is_empty() && !positions.is_empty() {
            keys.push(key);
            weights.push(positions)
        }
    }
    let matcher = AhoCorasick::builder().kind(Some(AhoCorasickKind::ContiguousNFA)).build(keys).ok()?;
    Some(Patterns { matcher, weights })
}

fn patterns(lang: Locale) -> Option<&'static Patterns> {
    macro_rules! load {
        ($tag:literal) => {{
            static DATA: LazyLock<Option<Patterns>> = LazyLock::new(|| parse(resource!($tag, "hyph")));
            DATA.as_ref()
        }};
    }
    match lang {
        Locale::Fr => load!("fr"),
        Locale::Us => load!("en_US"),
        Locale::Gb => load!("en_GB"),
    }
}

/// Returns byte offsets leaving at least two graphemes before and three after a break.
pub fn hyphenate(word: &str, language: &Language) -> Vec<usize> {
    if word.len() > 256 || word.contains(char::is_whitespace) {
        return vec![];
    }
    let Some(data) = locale(language).and_then(patterns) else { return vec![] };
    let mut padded = String::from(".");
    let mut boundaries = vec![];
    for (offset, g) in word.grapheme_indices(true) {
        if g == "\u{ad}" {
            continue;
        }
        boundaries.push((offset, padded.len()));
        padded.push_str(&normalize(g).to_lowercase());
    }
    padded.push('.');
    let mut scores = vec![0; padded.len() + 1];
    // Liang patterns compete by maximum weight, odd weights permit breaks.
    for m in data.matcher.find_overlapping_iter(&padded) {
        if let Some(weights) = data.weights.get(m.pattern().as_usize()) {
            for &(pos, w) in weights {
                if let Some(score) = scores.get_mut(m.start() + pos) {
                    *score = (*score).max(w)
                }
            }
        }
    }
    boundaries
        .iter()
        .take(boundaries.len().saturating_sub(2))
        .skip(2)
        .filter_map(|&(offset, pos)| {
            (scores.get(pos).is_some_and(|s| s % 2 == 1) || word.get(..offset)?.ends_with('\u{ad}')).then_some(offset)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn patterns_and_minima() {
        for (tag, word) in [("fr", "Éducation"), ("fr", "E\u{301}ducation"), ("en-US", "hyphenation"), ("en-GB", "hyphenation")] {
            let cuts = hyphenate(word, &Language(tag.into()));
            assert!(!cuts.is_empty(), "{word}");
            for i in cuts {
                assert!(word.get(..i).is_some_and(|s| s.graphemes(true).count() >= 2));
                assert!(word.get(i..).is_some_and(|s| s.graphemes(true).count() >= 3));
            }
        }
        assert!(hyphenate("été", &Language::default()).is_empty());
        assert!(hyphenate("hyphenation", &Language("de".into())).is_empty());
    }
}
