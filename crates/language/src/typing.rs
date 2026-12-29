use crate::{Language, Locale, locale, spelling::address};
use rt_document::{MarkKind, Paragraph};
use std::ops::Range;

/// Formatting to apply together with a text edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Plain replacement.
    Text,
    /// Start a bulleted list.
    Bullets,
    /// Start decimal numbering at one.
    Numbering,
    /// Add a hyperlink mark with the given target.
    Link(String),
}

/// One undoable operation relative to the paragraph after typing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    /// UTF-8 bytes to replace.
    pub range: Range<usize>,
    /// Text to restore on undo.
    pub original: String,
    /// New visible text.
    pub replacement: String,
    /// Optional structural change in the same undo transaction.
    pub action: Action,
}

fn edit(start: usize, old: &str, new: &str, action: Action) -> Correction {
    Correction { range: start..start + old.len(), original: old.into(), replacement: new.into(), action }
}

/// Switches for one locale. Keep a separate instance per language.
#[derive(Clone, Debug)]
pub struct AutoCorrect {
    /// Convert double quotes to paired quotation marks.
    pub quotes: bool,
    /// Insert non-breaking spaces before French punctuation.
    pub french_spacing: bool,
    /// Replace straight apostrophes.
    pub apostrophes: bool,
    /// Convert dashes, ellipses, arrows, fractions and copyright signs.
    pub symbols: bool,
    /// Capitalize a completed first word.
    pub sentences: bool,
    /// Lowercase the second of two initial capitals.
    pub capitals: bool,
    /// Recognize paragraph list markers.
    pub lists: bool,
    /// Mark links on a trailing space.
    pub links: bool,
    french: bool,
}

impl AutoCorrect {
    /// Returns default switches for supported languages.
    pub fn new(language: &Language) -> Option<Self> {
        let french = locale(language)? == Locale::Fr;
        Some(Self {
            quotes: true,
            french_spacing: french,
            apostrophes: true,
            symbols: true,
            sentences: true,
            capitals: true,
            lists: true,
            links: true,
            french,
        })
    }

    /// Checks the caret after insertion, respecting Code styles and existing hyperlinks.
    pub fn in_paragraph(&self, p: &Paragraph, caret: usize) -> Option<Correction> {
        if p.style.0.eq_ignore_ascii_case("code") {
            return None;
        }
        let correction = self.after_typing(p.text.get(..caret)?)?;
        let overlaps = |r: &Range<usize>| r.start < caret && r.end > correction.range.start;
        if p.marks.iter().any(|m| matches!(m.kind, MarkKind::Link { .. }) && overlaps(&m.range)) {
            return None;
        }
        let mut start = 0usize;
        for run in &p.runs {
            let end = start.checked_add(run.len)?;
            if overlaps(&(start..end)) && run.style.as_ref().is_some_and(|s| s.0.eq_ignore_ascii_case("code")) {
                return None;
            }
            start = end;
            if end >= caret {
                break;
            }
        }
        let tail = p.text.get(caret..)?.split(char::is_whitespace).next()?;
        if p.text.get(..caret)?.ends_with(':') && tail.starts_with([')', '(', '-', '/', '\\', 'D', 'P', ']']) {
            return None;
        }
        if !tail.is_empty() && (address(tail) || tail.contains(['.', '/', '@', '_'])) {
            return None;
        }
        Some(correction)
    }

    /// Proposes one edit for a prose paragraph prefix. Exclude externally marked code and links.
    pub fn after_typing(&self, text: &str) -> Option<Correction> {
        let (i, last) = text.char_indices().next_back()?;
        let before = text.get(..i)?;
        let line = text.rsplit(['\n', '\r']).next()?;
        let content = line.strip_suffix(char::is_whitespace).unwrap_or(line);
        let token = content.rsplit(char::is_whitespace).next()?;
        if token.len() > 2048 || text.matches('`').count() % 2 == 1 || code(content.strip_suffix(token)?) {
            return None;
        }
        if address(token) {
            return (self.links && last.is_whitespace()).then(|| link(text.len() - line.len() + content.len() - token.len(), token))?;
        }
        if code(line) || matches!(token.to_ascii_lowercase().as_str(), "http:" | "https:" | "ftp:" | "mailto:") {
            return None;
        }
        if self.lists && matches!(text, "- " | "1. ") {
            return Some(edit(0, text, "", if text == "- " { Action::Bullets } else { Action::Numbering }));
        }
        if last == '\'' {
            let open = before.is_empty() || before.ends_with(char::is_whitespace) || before.ends_with(['(', '[']);
            if open {
                return (self.quotes && !self.french).then(|| edit(i, "'", "‘", Action::Text));
            }
            let quoted = before.rsplit_once('\'').filter(|(left, inside)| {
                (left.is_empty() || left.ends_with(char::is_whitespace) || left.ends_with(['(', '['])) && inside.len() <= 256
            });
            if let Some((left, inside)) = quoted {
                if self.french || !self.quotes {
                    return None;
                }
                return Some(edit(left.len(), text.get(left.len()..)?, &format!("‘{inside}’"), Action::Text));
            }
            if (self.apostrophes && before.ends_with(char::is_alphabetic)) || (self.quotes && !self.french && before.contains('‘')) {
                return Some(edit(i, "'", "’", Action::Text));
            }
        }
        // A space after the colon disambiguates a spaced colon from a smiley.
        if self.french_spacing
            && last.is_whitespace()
            && let Some(base) = before.strip_suffix(" :")
            && base.ends_with(char::is_alphabetic)
        {
            return Some(edit(base.len(), " :", " :", Action::Text));
        }
        if last == ':' {
            let stem = token.strip_suffix(':')?;
            if stem.is_empty() || stem.contains(['/', ':']) || stem.ends_with(char::is_numeric) || stem.chars().count() == 1 {
                return None;
            }
        }
        if self.quotes && last == '"' {
            let open = before.is_empty() || before.ends_with(char::is_whitespace) || before.ends_with(['(', '[']);
            let new = match (self.french, open) {
                (true, true) => "« ",
                (true, false) => " »",
                (false, true) => "“",
                (false, false) => "”",
            };
            return Some(edit(i, "\"", new, Action::Text));
        }
        if self.french_spacing && ";:!?".contains(last) {
            let base = before.trim_end_matches(' ');
            if base.ends_with(|c: char| c.is_alphabetic() || (c.is_numeric() && last != ':') || ")»”".contains(c))
                && before.len() - base.len() < 128
            {
                return Some(edit(base.len(), text.get(base.len()..)?, &format!(" {last}"), Action::Text));
            }
        }
        if self.symbols {
            for (pattern, new) in [("...", "…"), ("--", "—"), ("->", "→"), ("(c)", "©"), ("(C)", "©")] {
                if text.ends_with(pattern) {
                    return Some(edit(text.len() - pattern.len(), pattern, new, Action::Text));
                }
            }
            if last.is_whitespace()
                && let Some(new) = fraction(token)
            {
                return Some(edit(i - token.len(), token, new, Action::Text));
            }
        }
        if !last.is_whitespace() && !",!?;:".contains(last) {
            return None;
        }
        self.case(before)
    }

    fn case(&self, before: &str) -> Option<Correction> {
        if crate::analysis::is_abbreviation(before) {
            return None;
        }
        let before = before.trim_end_matches(['.', '!', '?', '…']);
        let prefix = before.trim_end_matches(|c: char| c.is_alphabetic() || "’'-".contains(c));
        let word = before.get(prefix.len()..)?;
        if word.len() > 128 {
            return None;
        }
        let mut letters = word.char_indices();
        let (_, first) = letters.next()?;
        let preceding = prefix.trim_end_matches(|c: char| c.is_whitespace() || "«“(\"".contains(c));
        if self.sentences
            && first.is_lowercase()
            && (preceding.is_empty() || preceding.ends_with(['.', '!', '?', '…']))
            && !crate::analysis::is_abbreviation(preceding)
            && !prefix.ends_with('.')
        {
            return Some(edit(prefix.len(), &first.to_string(), &first.to_uppercase().to_string(), Action::Text));
        }
        let (pos, second) = letters.next()?;
        if self.capitals && first.is_uppercase() && second.is_uppercase() && letters.next().is_some_and(|(_, c)| c.is_lowercase()) {
            return Some(edit(prefix.len() + pos, &second.to_string(), &second.to_lowercase().to_string(), Action::Text));
        }
        None
    }
}

fn fraction(s: &str) -> Option<&'static str> {
    Some(match s {
        "1/2" => "½",
        "1/3" => "⅓",
        "2/3" => "⅔",
        "1/4" => "¼",
        "3/4" => "¾",
        "1/8" => "⅛",
        "3/8" => "⅜",
        "5/8" => "⅝",
        "7/8" => "⅞",
        _ => return None,
    })
}

fn code(line: &str) -> bool {
    let s = line.trim_start();
    ["let ", "fn ", "const ", "var ", "def ", "if ", "return ", "function ", "//", "# ", "<"].iter().any(|p| s.starts_with(p))
        || s.contains(['{', '}', '_', '=', '\\'])
        || s.contains("::")
        || s.contains("();")
}

fn link(start: usize, token: &str) -> Option<Correction> {
    let s = token.trim_end_matches(['.', ',', ';', ')', '!', '?']);
    let target = if s.starts_with("https://") || s.starts_with("http://") {
        s.to_owned()
    } else if s.contains(':') {
        return None;
    } else if let Some((user, host)) = s.split_once('@') {
        if user.is_empty() || !host.contains('.') {
            return None;
        }
        format!("mailto:{s}")
    } else {
        format!("https://{s}")
    };
    Some(edit(start, s, s, Action::Link(target)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rt_document::Mark;
    #[test]
    fn reversible() -> OptionResult {
        let rules = AutoCorrect::new(&Language::default()).ok_or("fr")?;
        for (text, expected) in [
            ("\"", "« "),
            ("« été\"", "« été »"),
            ("Bonjour !", "Bonjour !"),
            ("quoi?", "quoi ?"),
            ("oui;", "oui ;"),
            ("ici:", "ici :"),
            ("Voici : ", "Voici : "),
            ("l'", "l’"),
            ("--", "—"),
            ("...", "…"),
            ("->", "→"),
            ("(c)", "©"),
            ("1/2 ", "½ "),
            ("3/4 ", "¾ "),
            ("Fin. école ", "Fin. École "),
            ("DEux ", "Deux "),
        ] {
            let op = rules.after_typing(text).ok_or("edit")?;
            let mut actual = text.to_owned();
            assert_eq!(text.get(op.range.clone()), Some(op.original.as_str()));
            actual.replace_range(op.range.clone(), &op.replacement);
            assert_eq!(actual, expected);
            actual.replace_range(op.range.start..op.range.start + op.replacement.len(), &op.original);
            assert_eq!(actual, text);
        }
        Ok(())
    }
    type OptionResult = Result<(), &'static str>;

    #[test]
    fn structure() -> OptionResult {
        let mut rules = AutoCorrect::new(&Language("en".into())).ok_or("en")?;
        for (s, action) in [
            ("- ", Action::Bullets),
            ("1. ", Action::Numbering),
            ("Visit https://test.org/?x=1 ", Action::Link("https://test.org/?x=1".into())),
            ("a_b@test.org ", Action::Link("mailto:a_b@test.org".into())),
        ] {
            assert_eq!(rules.after_typing(s).map(|op| op.action), Some(action));
        }
        assert!(rules.after_typing("Hi!").is_none());
        rules.links = false;
        rules.symbols = false;
        for s in ["https://example.org ", "..."] {
            assert!(rules.after_typing(s).is_none())
        }
        Ok(())
    }

    #[test]
    fn protected() -> OptionResult {
        let rules = AutoCorrect::new(&Language::default()).ok_or("fr")?;
        for s in ["https:", "https://a.fr/?", "a@b.fr!", "`foo --", "let a = \"", "fn main() {", "x = y ->", "12:"] {
            assert!(rules.after_typing(s).is_none(), "{s}");
        }
        let mut p = Paragraph::new("été!");
        assert!(rules.in_paragraph(&p, 1).is_none());
        assert!(rules.in_paragraph(&p, p.text.len()).is_some());
        p.marks.push(Mark { range: 0..p.text.len(), kind: MarkKind::Link { url: String::new(), title: String::new() } });
        assert!(rules.in_paragraph(&p, p.text.len()).is_none());
        assert!(rules.in_paragraph(&Paragraph::styled("...", "Code"), 3).is_none());
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn protected_contexts() -> Result<(), &'static str> {
    let fr = AutoCorrect::new(&Language::default()).ok_or("fr")?;
    let en = AutoCorrect::new(&Language("en".into())).ok_or("en")?;
    for s in ["etc.", "vs.", "e.g.", "i.e.", "p.", "cf.", "ex.", "M.", "Mme.", "Dr.", "St.", "No.", "J.", "J.R.", "Mme"] {
        for rules in [&fr, &en] {
            assert!(rules.after_typing(&format!("{s} exemple ")).is_none(), "{s}");
            assert!(rules.after_typing(&format!("{s} ")).is_none(), "{s}");
        }
    }
    for s in ["C:", "disque d:", "12:", "2:", "a:b:", "/tmp/doc:", "Salut :", "'cité'"] {
        assert!(fr.after_typing(s).is_none(), "{s}")
    }
    for s in [r"C:\Users", "12:30", "3:4", "salut:)", "salut :-D"] {
        let p = Paragraph::new(s);
        assert!(fr.in_paragraph(&p, s.find(':').ok_or("colon")? + 1).is_none());
    }
    for (s, r) in [("'", "‘"), ("‘ok'", "’"), ("'ok'", "‘ok’"), ("don'", "’")] {
        assert_eq!(en.after_typing(s).ok_or("quote")?.replacement, r)
    }
    Ok(())
}
