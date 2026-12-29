//! Writer language services. All offsets are UTF-8 bytes in the original text.
use rt_core::Language;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Locale {
    Fr,
    Us,
    Gb,
}

fn locale(language: &Language) -> Option<Locale> {
    let mut fields = language.0.split(['-', '_']);
    let base = fields.next()?;
    if base.eq_ignore_ascii_case("fr") {
        Some(Locale::Fr)
    } else if base.eq_ignore_ascii_case("en") {
        Some(if fields.any(|f| f.eq_ignore_ascii_case("gb")) { Locale::Gb } else { Locale::Us })
    } else {
        None
    }
}

fn inflate(bytes: &[u8]) -> Option<String> {
    String::from_utf8(miniz_oxide::inflate::decompress_to_vec_with_limit(bytes, 2_000_000).ok()?).ok()
}

macro_rules! resource {
    ($tag:literal,$ext:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $tag, ".", $ext))
    };
}

mod breaks;
pub use breaks::hyphenate;
mod analysis;
pub use analysis::{Statistics, detect_language, statistics};
mod grammar;
pub use grammar::{Diagnostic, grammar};
mod typing;
pub use typing::{Action, AutoCorrect, Correction};
mod spelling;
mod suggest;
pub use spelling::Dictionaries;

fn dictionary(lang: Locale) -> Option<&'static spellbook::Dictionary> {
    macro_rules! load {
        ($tag:literal) => {{
            static DICT: LazyLock<Option<spellbook::Dictionary>> =
                LazyLock::new(|| spellbook::Dictionary::new(&inflate(resource!($tag, "aff"))?, &inflate(resource!($tag, "dic"))?).ok());
            DICT.as_ref()
        }};
    }
    match lang {
        Locale::Fr => load!("fr"),
        Locale::Us => load!("en_US"),
        Locale::Gb => load!("en_GB"),
    }
}

fn normalize(word: &str) -> String {
    word.nfc()
        .filter(|&c| c != '\u{ad}')
        .map(|c| match c {
            '’' | 'ʼ' => '\'',
            '‑' | '‐' => '-',
            _ => c,
        })
        .collect()
}

mod thesaurus;
pub use thesaurus::{SynonymGroup, synonym_groups, synonyms};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resources() {
        for lang in [Locale::Fr, Locale::Us, Locale::Gb] {
            assert!(dictionary(lang).is_some())
        }
        assert!(synonyms("Heureux", &Language::default()).contains(&"joyeux".into()));
        assert!(synonyms("heureux", &Language("en".into())).is_empty());
    }
}

#[cfg(test)]
#[test]
fn bounded_input() {
    let lang = Language::default();
    let dict = Dictionaries::bundled();
    let huge = "é".repeat(100_000);
    assert!(dict.check(&huge, &lang).is_empty());
    assert!(dict.suggest(&huge, &lang).is_empty());
    assert!(hyphenate(&huge, &lang).is_empty());
    assert!(synonyms(&huge, &lang).is_empty());
    assert_eq!(grammar(&"(".repeat(50_000), &lang).len(), 10_000);
    assert!(dict.suggest("mispeled", &Language("en-US".into())).iter().any(|s| s == "misspelled"));
}
