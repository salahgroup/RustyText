use crate::{
    Language, Locale, locale, normalize,
    spelling::{address, chunks, tokens},
};
use std::ops::Range;

/// Localized non-mutating diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Byte range of the problem.
    pub range: Range<usize>,
    /// Explanation in the requested language.
    pub message: &'static str,
}

const LIMIT: usize = 10_000;

/// Checks repetition, spacing, punctuation and balanced parentheses, up to 10,000 issues.
pub fn grammar(text: &str, language: &Language) -> Vec<Diagnostic> {
    let Some(lang) = locale(language) else { return vec![] };
    let fr = lang == Locale::Fr;
    let mut result = vec![];
    let mut stack = vec![];
    let mut previous = None;
    let mut end = 0;
    for (at, chunk) in chunks(text) {
        if result.len() >= LIMIT {
            break;
        }
        if let Some(gap) = text.get(end..at) {
            spaces(gap, end, fr, &mut result)
        }
        let before = text.get(..at).and_then(|s| s.chars().next_back());
        end = at + chunk.len();
        if address(chunk) || chunk.contains('`') {
            previous = None;
            continue;
        }
        for (start, w) in tokens(chunk) {
            if result.len() >= LIMIT {
                break;
            }
            if w.len() > 128 {
                previous = None;
                continue;
            }
            let key = normalize(w).to_lowercase();
            if let Some((last, word)) = &previous
                && *word == key
                && !idiomatic(&key, fr)
                && text.get(*last..at + start).is_some_and(|s| s.chars().all(char::is_whitespace))
            {
                result
                    .push(Diagnostic {
                        range: at + start..at + start + w.len(), message: if fr { "Mot répété" } else { "Repeated word" }
                    })
            }
            previous = Some((at + start + w.len(), key));
        }
        let mut prev = before;
        let mut chars = chunk.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if result.len() >= LIMIT {
                break;
            }
            let pos = at + i;
            let next = chars.peek().map(|&(_, c)| c);
            let issue = match c {
                '(' if stack.len() < LIMIT => {
                    stack.push(pos);
                    None
                }
                ')' if stack.pop().is_none() => Some(("Parenthèse fermante isolée", "Unmatched closing parenthesis")),
                ',' | ';' | ':' | '!' | '?' if prev == Some(c) => Some(("Ponctuation répétée", "Repeated punctuation")),
                '.' | ',' | ';' | ':' | '!' | '?' => punctuation(prev, c, next, fr),
                _ => None,
            };
            if let Some((a, b)) = issue {
                result.push(Diagnostic { range: pos..pos + c.len_utf8(), message: if fr { a } else { b } })
            }
            prev = Some(c);
        }
    }
    if let Some(gap) = text.get(end..) {
        spaces(gap, end, fr, &mut result)
    }
    for pos in stack.into_iter().take(LIMIT.saturating_sub(result.len())) {
        result.push(Diagnostic { range: pos..pos + 1, message: if fr { "Parenthèse non fermée" } else { "Unclosed parenthesis" } })
    }
    result.sort_by_key(|d| d.range.start);
    result
}

fn idiomatic(word: &str, fr: bool) -> bool {
    if fr {
        matches!(
            word,
            "nous"
                | "vous"
                | "en"
                | "là"
                | "bien"
                | "très"
                | "tout"
                | "vite"
                | "non"
                | "oui"
                | "encore"
                | "jamais"
                | "plus"
                | "moins"
                | "pas"
                | "même"
                | "bon"
                | "si"
                | "soit"
        )
    } else {
        matches!(
            word,
            "had"
                | "that"
                | "is"
                | "was"
                | "can"
                | "do"
                | "very"
                | "really"
                | "so"
                | "more"
                | "never"
                | "no"
                | "yes"
                | "it"
                | "to"
                | "in"
                | "on"
                | "out"
                | "by"
        )
    }
}

fn spaces(gap: &str, offset: usize, fr: bool, result: &mut Vec<Diagnostic>) {
    let mut start = None;
    for (i, c) in gap.char_indices().chain([(gap.len(), '\n')]) {
        if result.len() >= LIMIT {
            break;
        }
        if c == ' ' {
            start.get_or_insert(i);
        } else if let Some(a) = start.take()
            && i - a > 1
        {
            result.push(Diagnostic { range: offset + a..offset + i, message: if fr { "Espaces multiples" } else { "Multiple spaces" } })
        }
    }
}

fn punctuation(prev: Option<char>, c: char, next: Option<char>, fr: bool) -> Option<(&'static str, &'static str)> {
    if prev.is_some_and(char::is_numeric) && next.is_some_and(char::is_numeric) {
        return None;
    }
    if fr && ";:!?".contains(c) {
        if prev.is_some_and(|p| p.is_alphanumeric() || p == ' ' || p == ')') {
            return Some(("Espace insécable attendue", "Non-breaking space required"));
        }
    } else if prev.is_some_and(|p| matches!(p, ' ' | '\u{a0}' | '\u{202f}')) {
        return Some(("Espace avant la ponctuation", "Unexpected space before punctuation"));
    }
    if next.is_some_and(char::is_alphabetic) && prev.is_some_and(char::is_alphanumeric) {
        return Some(("Espace manquante après la ponctuation", "Missing space after punctuation"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bilingual_ranges() {
        for (tag, text, count, first) in [("fr", "Été été  (oui!", 4, "Mot répété"), ("en", "One one  (yes ,ok", 4, "Repeated word")]
        {
            let issues = grammar(text, &Language(tag.into()));
            assert_eq!(issues.len(), count, "{issues:?}");
            assert_eq!(issues.first().map(|d| d.message), Some(first));
            assert!(issues.iter().all(|d| text.get(d.range.clone()).is_some()));
        }
        assert!(grammar("12:30 (3,14) ! https://ex.fr?q=x", &Language::default()).is_empty());
        assert_eq!(grammar(")!!", &Language("en".into())).len(), 2);
    }
}

#[test]
fn normal_repetitions() {
    for (tag, text) in [("fr", "Nous nous sommes vus et vous vous êtes parlé."), ("en", "She had had enough. I know that that works.")] {
        let lang = Language(tag.into());
        assert!(grammar(text, &lang).is_empty());
        assert_eq!(grammar("test test", &lang).len(), 1);
    }
}
