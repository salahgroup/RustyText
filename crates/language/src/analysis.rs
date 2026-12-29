use crate::{
    Language, Locale, dictionary, normalize,
    spelling::{address, chunks, tokens},
};
use unicode_segmentation::UnicodeSegmentation;

/// Counts for plain text, with one paragraph per line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Statistics {
    /// Unicode words, joining hyphenated compounds.
    pub words: usize,
    /// Extended grapheme clusters, excluding paragraph separators.
    pub characters: usize,
    /// Graphemes excluding Unicode whitespace.
    pub characters_without_spaces: usize,
    /// Unicode sentences containing letters or numbers.
    pub sentences: usize,
    /// Includes blank lines, zero for empty input.
    pub paragraphs: usize,
    /// Seconds rounded up at 200 words per minute.
    pub reading_seconds: usize,
}

/// Counts graphemes and applies Unicode word and sentence boundaries.
pub fn statistics(text: &str) -> Statistics {
    let mut result = Statistics { paragraphs: usize::from(!text.is_empty()), ..Default::default() };
    for g in text.graphemes(true) {
        if matches!(g, "\n" | "\r" | "\r\n" | "\u{2029}") {
            result.paragraphs += 1;
            continue;
        }
        result.characters += 1;
        if !g.starts_with(char::is_whitespace) {
            result.characters_without_spaces += 1
        }
    }
    for (_, chunk) in chunks(text) {
        if address(chunk) {
            result.words += 1;
            continue;
        }
        let mut last = None;
        for (i, w) in chunk.unicode_word_indices() {
            if !matches!(last.and_then(|end| chunk.get(end..i)), Some("-" | "‐" | "‑" | "’" | "'")) {
                result.words += 1;
            }
            last = Some(i + w.len());
        }
    }
    let mut abbreviation = false;
    for sentence in text.unicode_sentences() {
        if !abbreviation {
            result.sentences += 1
        }
        abbreviation = is_abbreviation(sentence.trim_end());
    }
    result.reading_seconds = ((result.words as u64 * 60).div_ceil(200)) as usize;
    result
}

/// Votes by distinctive vocabulary over at most 256 words, defaulting English ties to US.
pub fn detect_language(text: &str) -> Option<Language> {
    let mut fr = 0;
    let mut en = 0;
    let mut british = 0;
    for (_, raw) in chunks(text)
        .filter(|(_, s)| !address(s))
        .flat_map(|(_, s)| tokens(s))
        .filter(|(_, s)| s.len() <= 64 && s.contains(char::is_alphabetic))
        .take(256)
    {
        let s = normalize(raw).to_lowercase();
        let french = dictionary(Locale::Fr)?.check(&s);
        let us = dictionary(Locale::Us)?.check(&s);
        let gb = dictionary(Locale::Gb)?.check(&s);
        british += i32::from(gb) - i32::from(us);
        match (french, us || gb) {
            (true, false) => fr += 1,
            (false, true) => en += 1,
            _ => {}
        }
        match s.as_str() {
            "la" | "le" | "les" | "des" | "une" | "du" | "et" | "est" | "dans" | "pour" | "nous" | "vous" | "avec" | "sur" | "je"
            | "ce" | "qui" | "que" | "à" => fr += 2,
            "the" | "is" | "an" | "are" | "and" | "with" | "of" | "it" | "this" | "that" | "we" | "you" | "for" | "to" | "in" => en += 2,
            _ => {}
        }
    }
    if fr == en {
        return None;
    }
    Some(Language(
        if fr > en {
            "fr-FR"
        } else if british > 0 {
            "en-GB"
        } else {
            "en-US"
        }
        .into(),
    ))
}

pub(crate) fn is_abbreviation(text: &str) -> bool {
    let Some(token) = text.split_whitespace().next_back() else { return false };
    if token.len() > 24 {
        return false;
    }
    let token = token.trim_start_matches(['(', '«', '“']);
    let Some(base) = token.strip_suffix('.') else { return false };
    base.split('.').all(|part| part.chars().count() == 1 && part.starts_with(char::is_alphabetic))
        || matches!(
            base.to_ascii_lowercase().as_str(),
            "etc"
                | "vs"
                | "cf"
                | "ex"
                | "mme"
                | "mlle"
                | "dr"
                | "mr"
                | "mrs"
                | "ms"
                | "st"
                | "no"
                | "prof"
                | "fig"
                | "vol"
                | "pp"
                | "chap"
                | "jr"
                | "sr"
                | "env"
                | "av"
                | "art"
                | "dept"
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts() {
        assert_eq!(statistics(""), Statistics::default());
        let sample = statistics("L’été arrive. Hello world!");
        assert_eq!((sample.words, sample.characters, sample.characters_without_spaces), (4, 26, 23));
        assert_eq!(
            statistics("L’été.\r\nHi!"),
            Statistics { words: 2, characters: 9, characters_without_spaces: 9, sentences: 2, paragraphs: 2, reading_seconds: 1 }
        );
        assert_eq!(statistics("e\u{301} 👩‍🔬").characters_without_spaces, 2);
        assert_eq!(statistics("M. Dupont arrive. Hello!").sentences, 2);
        assert_eq!(statistics("arc-en-ciel can't 3.14 中文").words, 5);
        assert_eq!(statistics(&"hello ".repeat(200)).reading_seconds, 60);
    }

    #[test]
    fn languages() {
        for (text, tag) in [
            ("Le ciel est bleu aujourd’hui.", "fr-FR"),
            ("The color of the theater is red.", "en-US"),
            ("The colour of the theatre is red.", "en-GB"),
        ] {
            assert_eq!(detect_language(text), Some(Language(tag.into())));
        }
        assert_eq!(detect_language("123..."), None);
    }
}
