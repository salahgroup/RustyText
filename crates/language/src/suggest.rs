use crate::{LazyLock, Locale, inflate};
use rapidfuzz::distance::osa::{self, BatchComparator};
use spellbook::Dictionary;

pub(super) fn rank(root: &str, lang: Locale, dict: &Dictionary) -> Vec<String> {
    let lower = root.to_lowercase();
    let mut preferred = split_words(&lower, lang, dict);
    if lang != Locale::Fr {
        let mut out = english(root, &lower, dict);
        if lower.len() > 4 && out.iter().any(|s| doubled(&lower, s)) {
            preferred.clear()
        }
        out.sort_by_key(|s| {
            (osa::distance(root.chars(), s.chars()), !s.starts_with(root.chars().next().unwrap_or_default()), !doubled(&lower, s))
        });
        promote(&mut out, &mut preferred, root);
        return out;
    }
    static STEMS: LazyLock<String> = LazyLock::new(|| inflate(resource!("fr", "dic")).unwrap_or_default());
    preferred.extend(replacements(&lower, dict));
    let scorer = BatchComparator::new(lower.chars());
    let length = lower.chars().count();
    let limit = (length / 3).clamp(1, 3);
    let mut candidates = vec![];
    for line in STEMS.lines().skip(1) {
        let (stem, flags) = line.split_once('/').unwrap_or((line, ""));
        if stem.chars().count().abs_diff(length) > limit || flags.contains("--") || flags.contains("{}") {
            continue;
        }
        let distance = scorer.distance(stem.chars());
        if distance <= limit {
            candidates.push(stem.to_owned())
        }
    }
    // Include inflected forms for transpositions, extra letters and missing doubles.
    for (i, c) in lower.char_indices() {
        let mut shorter = lower.clone();
        shorter.remove(i);
        candidates.push(shorter);
        let mut longer = lower.clone();
        longer.insert(i, c);
        candidates.push(longer);
        if let Some(next) = lower.get(i + c.len_utf8()..).and_then(|s| s.chars().next()) {
            let mut swapped = lower.clone();
            swapped.remove(i);
            swapped.insert(i + next.len_utf8(), c);
            candidates.push(swapped);
        }
    }
    candidates.sort_by_cached_key(|s| {
        (scorer.distance(s.chars()), !s.starts_with(lower.chars().next().unwrap_or_default()), s.chars().count().abs_diff(length))
    });
    let mut out = vec![];
    for mut s in candidates {
        if root.starts_with(char::is_uppercase)
            && let Some(c) = s.chars().next()
        {
            s.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
        }
        if !out.contains(&s) && dict.check(&s) {
            out.push(s)
        }
        if out.len() == 10 {
            break;
        }
    }
    promote(&mut out, &mut preferred, root);
    out
}

fn doubled(word: &str, candidate: &str) -> bool {
    candidate.char_indices().any(|(i, c)| {
        if !candidate.get(..i).is_some_and(|s| s.ends_with(c)) {
            return false;
        }
        let mut shorter = candidate.to_owned();
        shorter.remove(i);
        shorter == word
    })
}

fn promote(out: &mut Vec<String>, preferred: &mut Vec<String>, root: &str) {
    for mut s in preferred.drain(..).rev() {
        if root.starts_with(char::is_uppercase)
            && let Some(c) = s.chars().next()
        {
            s.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
        }
        out.retain(|v| v != &s);
        out.insert(0, s);
    }
}

fn split_words(word: &str, lang: Locale, dict: &Dictionary) -> Vec<String> {
    let mut out = vec![];
    for (i, _) in word.char_indices().skip(1) {
        let Some((a, b)) = word.split_at_checked(i) else { continue };
        if b.chars().count() < 2 || !dict.check(a) || !dict.check(b) {
            continue;
        }
        let prefixes = if lang == Locale::Fr {
            "bien parce tout très en de à il je tu nous vous plus moins sans ce chaque quelque"
        } else {
            "a an the on of to for with very you we they it is do at as and"
        };
        let likely = prefixes.split_whitespace().any(|p| p == a);
        if likely {
            out.push(format!("{a} {b}"))
        }
    }
    out
}

// Prefer dictionary-specified spelling confusions to arbitrary edits at the same distance.
fn replacements(word: &str, dict: &Dictionary) -> Vec<String> {
    static RULES: LazyLock<String> = LazyLock::new(|| {
        inflate(resource!("fr", "aff")).unwrap_or_default().lines().filter_map(|s| s.strip_prefix("REP ")).collect::<Vec<_>>().join("\n")
    });
    let mut out = vec![];
    if let Some(base) = word.strip_suffix('s')
        && dict.check(base)
    {
        out.push(base.to_owned())
    }
    for line in RULES.lines() {
        let Some((from, to)) = line.split_once(' ') else { continue };
        for (i, _) in word.match_indices(from) {
            let mut s = word.to_owned();
            s.replace_range(i..i + from.len(), to);
            if dict.check(&s) {
                out.push(s)
            }
        }
    }
    out
}

fn english(root: &str, lower: &str, dict: &Dictionary) -> Vec<String> {
    let mut out = vec![];
    dict.suggester().with_ngram_suggestions(false).suggest(root, &mut out);
    if out.is_empty() && root.len() <= 24 && root.is_ascii() && root.chars().all(char::is_alphabetic) {
        // Two omitted doubles can survive a single-edit pass in inflected words.
        for (i, c) in root.char_indices() {
            for (j, d) in root.char_indices().skip(i + 1) {
                let mut candidate = root.to_owned();
                candidate.insert(j, d);
                candidate.insert(i, c);
                if dict.check(&candidate) && !out.contains(&candidate) {
                    out.push(candidate)
                }
            }
        }
    }
    if out.is_empty() && lower.len() <= 24 {
        // A doubled consonant can be attached to the wrong syllable.
        for (i, c) in lower.char_indices() {
            if lower.get(..i).is_some_and(|s| s.ends_with(c)) {
                let mut short = lower.to_owned();
                short.remove(i);
                for (j, d) in short.char_indices() {
                    let mut guess = short.clone();
                    guess.insert(j, d);
                    if dict.check(&guess) && !out.contains(&guess) {
                        out.push(guess)
                    }
                }
            }
        }
    }
    out
}
