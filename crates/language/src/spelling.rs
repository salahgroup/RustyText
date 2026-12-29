use super::{Language, Locale, dictionary, locale, normalize};
use std::{collections::BTreeSet, ops::Range};
use unicode_normalization::char::is_combining_mark;

type Entries = BTreeSet<(Locale, String)>;

/// Shared lazy dictionaries with personal and session word lists per instance.
#[derive(Default)]
pub struct Dictionaries {
    personal: Entries,
    ignored: Entries,
}

fn entry(word: &str, language: &Language) -> Option<(Locale, String)> {
    if word.is_empty() || word.len() > 128 {
        return None;
    }
    Some((locale(language)?, normalize(word).to_lowercase()))
}

fn insert(set: &mut Entries, word: &str, language: &Language) -> bool {
    set.len() < 10_000 && entry(word, language).is_some_and(|e| set.insert(e))
}

impl Dictionaries {
    /// Dictionaries shipped with RustyText: French and English.
    pub fn bundled() -> Self {
        Self::default()
    }

    /// Adds a personal word, up to 10,000 words of 128 bytes each.
    pub fn add_word(&mut self, word: &str, language: &Language) -> bool {
        insert(&mut self.personal, word, language)
    }

    /// Forgets a personal entry.
    pub fn remove_word(&mut self, word: &str, language: &Language) -> bool {
        entry(word, language).is_some_and(|e| self.personal.remove(&e))
    }

    /// Lists normalized words for persistence by the caller.
    pub fn personal_words(&self, language: &Language) -> impl Iterator<Item = &str> {
        let lang = locale(language);
        self.personal.iter().filter(move |(l, _)| Some(*l) == lang).map(|(_, w)| w.as_str())
    }

    /// Ignores a word until session reset, with the same limits as personal words.
    pub fn ignore(&mut self, word: &str, language: &Language) -> bool {
        insert(&mut self.ignored, word, language)
    }

    /// Clears session exceptions.
    pub fn clear_ignored(&mut self) {
        self.ignored.clear()
    }

    /// Misspellings in byte order, capped at 10,000. Unsupported languages yield none.
    pub fn check(&self, text: &str, language: &Language) -> Vec<Range<usize>> {
        self.check_mixed(text, std::slice::from_ref(language))
    }

    /// Accepts words from any selected dictionary, with per-language exceptions.
    pub fn check_mixed(&self, text: &str, languages: &[Language]) -> Vec<Range<usize>> {
        let mut active = Vec::new();
        for lang in languages.iter().filter_map(locale) {
            if !active.iter().any(|(l, _)| *l == lang)
                && let Some(dict) = dictionary(lang)
            {
                active.push((lang, dict));
            }
            if active.len() == 3 {
                break;
            }
        }
        if active.is_empty() {
            return vec![];
        }
        let mut errors = Vec::new();
        for (start, chunk) in chunks(text) {
            if address(chunk) || chunk.contains(['_', '`']) {
                continue;
            }
            for (at, raw) in tokens(chunk) {
                if raw.len() > 128 || raw.contains(char::is_numeric) || raw.chars().all(|c| c.is_uppercase()) && raw.chars().count() <= 6 {
                    continue;
                }
                let word = normalize(raw);
                if !active.iter().any(|&(lang, dict)| self.accepts(&word, lang, dict)) {
                    errors.push(start + at..start + at + raw.len());
                    if errors.len() >= 10_000 {
                        return errors;
                    }
                }
            }
        }
        errors
    }

    fn accepts(&self, word: &str, lang: Locale, dict: &spellbook::Dictionary) -> bool {
        let valid = |s: &str| {
            if !self.personal.is_empty() || !self.ignored.is_empty() {
                let key = (lang, s.to_lowercase());
                if self.personal.contains(&key) || self.ignored.contains(&key) {
                    return true;
                }
            }
            familiar_name(s) || dict.check(s)
        };
        let (prefix, root) = elision(word, lang);
        if !prefix.is_empty() && !vowel(root) {
            return false;
        }
        if valid(word) {
            return true;
        }
        word.split('-').all(|part| {
            let (prefix, root) = elision(part, lang);
            if !prefix.is_empty() && !vowel(root) {
                return false;
            }
            (part != word || !prefix.is_empty()) && valid(root)
                || (lang == Locale::Fr && root.contains("oe") && valid(&root.replace("oe", "œ")))
        })
    }

    /// At most ten words, best first, retaining French elision prefixes.
    pub fn suggest(&self, word: &str, language: &Language) -> Vec<String> {
        if word.is_empty() || word.len() > 64 || address(word) || word.contains(char::is_numeric) {
            return vec![];
        }
        let Some(lang) = locale(language) else { return vec![] };
        let Some(dict) = dictionary(lang) else { return vec![] };
        let normalized = normalize(word);
        let (prefix, root) = elision(&normalized, lang);
        let mut out = vec![];
        if !root.is_empty() && !familiar_name(root) && !dict.check(root) {
            out = crate::suggest::rank(root, lang, dict);
        }
        if !prefix.is_empty() {
            out.retain(|s| vowel(s))
        }
        out.truncate(10);
        for item in &mut out {
            item.insert_str(0, prefix);
            if word.contains('’') {
                *item = item.replace('\'', "’")
            }
        }
        out
    }
}

fn vowel(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.to_lowercase().any(|c| "aàâäeéèêëiîïoôöuùûühyœæ".contains(c)))
}

fn elision(word: &str, lang: Locale) -> (&str, &str) {
    if lang == Locale::Fr
        && let Some((head, root)) = word.split_once('\'')
        && matches!(
            head.to_lowercase().as_str(),
            "l" | "d" | "s" | "m" | "t" | "n" | "j" | "c" | "qu" | "jusqu" | "lorsqu" | "puisqu" | "quelqu" | "presqu"
        )
    {
        return (word.get(..head.len() + 1).unwrap_or_default(), root);
    }
    ("", word)
}

pub(crate) fn address(s: &str) -> bool {
    s.contains("://")
        || s.contains('@')
        || s.starts_with("www.")
        || s.split('/').next().is_some_and(|host| {
            host.trim_end_matches(['.', ',', '!', ')', '?']).rsplit_once('.').is_some_and(|(name, tld)| {
                !name.is_empty() && matches!(tld, "fr" | "org" | "com" | "net" | "io" | "edu" | "uk" | "dev" | "de" | "eu" | "ch" | "ca")
            })
        })
}

pub(crate) fn chunks(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_whitespace().map(|s| (s.as_ptr() as usize - text.as_ptr() as usize, s))
}

pub(crate) fn tokens(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let join = ['\'', '’', 'ʼ', '-', '‐', '‑', '\u{ad}'];
    text.split(move |c: char| !c.is_alphanumeric() && !join.contains(&c) && !is_combining_mark(c))
        .map(move |s| s.trim_matches(join))
        .filter(|s| !s.is_empty())
        .map(|s| (s.as_ptr() as usize - text.as_ptr() as usize, s))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words() {
        let d = Dictionaries::bundled();
        for (tag, text) in [
            ("fr", "L’été qu'il aujourd’hui l'école arc-en-ciel ONU 13h30 R2D2 https://exemple.fr/a?b @abc"),
            ("en-US", "can't don’t color"),
            ("EN_gb", "colour centre"),
        ] {
            assert!(d.check(text, &Language(tag.into())).is_empty(), "{text}");
        }
        let fr = Language::default();
        assert_eq!(d.check("été bonjor", &fr), vec![6..12]);
        assert!(d.check("bonjor", &Language("de".into())).is_empty());
        for typo in ["bonjor", "l’écolle"] {
            let words = d.suggest(typo, &fr);
            assert!(words.len() <= 10 && words.iter().any(|w| w == "bonjour" || w == "l’école"), "{words:?}");
        }
    }

    #[test]
    fn mixed() {
        let d = Dictionaries::bundled();
        let languages = [Language::default(), Language("en-US".into())];
        let text = "école Thursday bonjor";
        let errors = d.check_mixed(text, &languages);
        assert_eq!(errors.iter().filter_map(|r| text.get(r.clone())).collect::<Vec<_>>(), ["bonjor"]);
        assert!(d.suggest("l’écolle", &Language::default()).iter().all(|s| s != "l’colle"));
        assert!(!d.check("l'chat", &Language::default()).is_empty());
    }
    #[test]
    fn exceptions() {
        let mut d = Dictionaries::default();
        let fr = Language::default();
        assert!(d.add_word("Zzabc", &fr) && d.ignore("zzyxx", &fr));
        assert!(d.check("zzabc Zzyxx", &fr).is_empty());
        assert_eq!(d.personal_words(&fr).collect::<Vec<_>>(), ["zzabc"]);
        d.clear_ignored();
        assert!(d.remove_word("zzabc", &fr));
        assert_eq!(d.check("zzabc Zzyxx", &fr).len(), 2);
    }
}

#[cfg(test)]
#[test]
fn known_errors() {
    let d = Dictionaries::bundled();
    for (tag, sample) in [
        (
            "fr",
            "bonjor ortografe l’écolle maiosn anticonstitutionelle fotte françias ordinatuer présantation documment langgue écrriture excepttion livvre dictionaire",
        ),
        ("en-US", "helllo langauge writting mispeled internationl"),
        ("en-GB", "helllo langauge writting mispeled internationl"),
    ] {
        let errors = d.check(sample, &Language(tag.into()));
        assert_eq!(errors.len(), sample.split_whitespace().count(), "{tag} {errors:?}");
    }
}

// Original, case-sensitive supplement shared by all three spelling dictionaries.
fn familiar_name(s: &str) -> bool {
    const NAMES: &str = "
    Alice Antoine Arthur Audrey Benjamin Camille Charles Charlotte Chloé Claire Clément David Emma Émilie Élodie
    François Gabriel Hugo Inès Jacques Jean Julie Léa Louis Lucas Lucie Louise Marie Nicolas Paul Pierre Sophie Zoé
    Mohamed Mohammed Ahmed Fatima Aïcha Amélie Thomas Sarah Anna John James Emily Michael William Mary Robert Oliver
    France Allemagne Italie Espagne Belgique Suisse Canada Maroc Algérie Tunisie Sénégal Chine Japon Inde Brésil Australie
    England Britain America Germany Italy Spain China Japan Brazil Australia India Algeria Morocco Tunisia Switzerland
    Paris Marseille Toulouse Lyon Bordeaux Lille Strasbourg Nantes Nice Montpellier Bruxelles Genève Montréal Québec
    Dakar Alger Tunis Rabat Casablanca Abidjan Londres New York Tokyo Madrid Berlin Rome Beijing London Brussels Toronto
    Amsterdam Lisbonne Lisbon Dublin Zurich Sydney Vancouver Ottawa Barcelona Barcelone Munich Boston Chicago Francisco
    iPhone iPad iOS macOS Apple Android Google Gmail YouTube Microsoft Windows Excel PowerPoint OneDrive LinkedIn
    Facebook Instagram TikTok WhatsApp GitHub GitLab Linux Ubuntu Firefox Chrome Safari LibreOffice RustyText
    OpenAI ChatGPT Amazon Samsung Tesla Renault Peugeot Airbus Netflix Spotify Wikipédia Wikipedia Zoom Dropbox";
    static WORDS: std::sync::LazyLock<BTreeSet<&str>> = std::sync::LazyLock::new(|| NAMES.split_whitespace().collect());
    s.contains(char::is_uppercase) && WORDS.contains(s)
}

#[test]
fn proper_names() {
    let d = Dictionaries::bundled();
    for tag in ["fr", "en-US", "en-GB"] {
        let lang = Language(tag.into());
        assert!(d.check("Chloé Mohamed Londres Montréal France Tokyo iPhone GitHub WhatsApp", &lang).is_empty());
        assert!(!d.check("iPhnoe", &lang).is_empty());
    }
    assert!(!familiar_name("iphone"));
}
