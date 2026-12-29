//! Field instructions such as `PAGE \* roman`, to and from the model.

use crate::names::{FIELD_FORMATS, name, variant};
use rt_document::{FieldKind, NumberFormat};

/// Words and quoted strings of an instruction.
pub(crate) fn tokens(instr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = instr.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut word = String::new();
            while let Some(c) = chars.next().filter(|c| *c != '"') {
                word.push(if c == '\\' && matches!(chars.peek(), Some('"' | '\\')) { chars.next().unwrap_or(c) } else { c });
            }
            out.push(word);
        } else {
            let mut word = String::new();
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                word.push(c);
            }
            out.push(word);
        }
    }
    out
}

/// A quoted argument.
pub(crate) fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Target of a `HYPERLINK` instruction, as an address with its optional `#anchor`, and the tooltip.
pub(crate) fn hyperlink(instr: &str) -> Option<(String, String)> {
    let tokens = tokens(instr);
    let mut words = tokens.iter();
    if !words.next()?.eq_ignore_ascii_case("HYPERLINK") {
        return None;
    }
    let (mut url, mut anchor, mut tip) = (String::new(), String::new(), String::new());
    while let Some(word) = words.next() {
        match word.as_str() {
            "\\l" => anchor = words.next().cloned().unwrap_or_default(),
            "\\o" => tip = words.next().cloned().unwrap_or_default(),
            "\\t" => {
                words.next();
            }
            w if w.starts_with('\\') => {}
            w => url = w.to_owned(),
        }
    }
    if !anchor.is_empty() {
        url = format!("{url}#{anchor}");
    }
    (!url.is_empty()).then_some((url, tip))
}

/// The field a model kind stands for, when the instruction says nothing more than the kind can hold.
fn known(words: &[&str], locked: bool) -> Option<FieldKind> {
    let format = |name| variant(FIELD_FORMATS, name);
    let (&first, rest) = words.split_first()?;
    let kind = match (first.to_ascii_uppercase().as_str(), rest) {
        ("PAGE", []) => FieldKind::PageNumber { format: None, offset: 0 },
        ("PAGE", ["\\*", f]) => FieldKind::PageNumber { format: Some(format(f)?), offset: 0 },
        ("NUMPAGES", []) => FieldKind::PageCount,
        ("DATE", ["\\@", f]) => FieldKind::Date { format: (*f).into(), fixed: locked },
        ("TIME", ["\\@", f]) => FieldKind::Time { format: (*f).into(), fixed: locked },
        ("AUTHOR", []) => FieldKind::Author,
        ("TITLE", []) => FieldKind::Title,
        ("SUBJECT", []) => FieldKind::Subject,
        ("FILENAME", []) => FieldKind::FileName { with_path: false },
        ("FILENAME", ["\\p"]) => FieldKind::FileName { with_path: true },
        ("STYLEREF", [level]) => FieldKind::Chapter { level: level.strip_prefix("heading ").unwrap_or(level).parse().ok()? },
        ("REF", [bookmark, "\\h"]) => FieldKind::Reference { bookmark: (*bookmark).into(), page: false },
        ("PAGEREF", [bookmark, "\\h"]) => FieldKind::Reference { bookmark: (*bookmark).into(), page: true },
        ("SEQ", [n]) => FieldKind::Sequence { name: (*n).into(), format: NumberFormat::Decimal },
        ("SEQ", [n, "\\*", f]) => FieldKind::Sequence { name: (*n).into(), format: format(f)? },
        _ => return None,
    };
    Some(kind)
}

/// Kind of a field; what is not understood keeps its whole instruction.
pub(crate) fn parse(instr: &str, locked: bool) -> FieldKind {
    let tokens = tokens(instr);
    let mut words: Vec<&str> = tokens.iter().map(String::as_str).collect();
    if let Some(i) = words.windows(2).position(|w| w[0] == "\\*" && w[1].eq_ignore_ascii_case("MERGEFORMAT")) {
        words.drain(i..i + 2);
    }
    known(&words, locked).unwrap_or_else(|| FieldKind::Custom { code: instr.trim().to_owned() })
}

/// Instruction of a model field.
pub(crate) fn instruction(kind: &FieldKind) -> String {
    let format = |f: &NumberFormat| name(FIELD_FORMATS, f).map(|n| format!(" \\* {n}")).unwrap_or_default();
    match kind {
        FieldKind::PageNumber { format: f, .. } => format!("PAGE{}", f.as_ref().map(format).unwrap_or_default()),
        FieldKind::PageCount => "NUMPAGES".into(),
        FieldKind::Date { format: f, .. } => format!("DATE \\@ {}", quote(f)),
        FieldKind::Time { format: f, .. } => format!("TIME \\@ {}", quote(f)),
        FieldKind::Author => "AUTHOR".into(),
        FieldKind::Title => "TITLE".into(),
        FieldKind::Subject => "SUBJECT".into(),
        FieldKind::FileName { with_path } => if *with_path { "FILENAME \\p" } else { "FILENAME" }.into(),
        FieldKind::Chapter { level } => format!("STYLEREF \"heading {level}\""),
        FieldKind::Reference { bookmark, page } => format!("{} {bookmark} \\h", if *page { "PAGEREF" } else { "REF" }),
        FieldKind::Sequence { name, format: f } => {
            let switch = if *f == NumberFormat::Decimal { " \\* Arabic".into() } else { format(f) };
            format!("SEQ {name}{switch}")
        }
        FieldKind::Custom { code } => code.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_round_trip() {
        for kind in [
            FieldKind::PageNumber { format: Some(NumberFormat::LowerRoman), offset: 0 },
            FieldKind::Date { format: "d MMMM yyyy".into(), fixed: false },
            FieldKind::Chapter { level: 2 },
            FieldKind::Reference { bookmark: "_Ref1".into(), page: true },
            FieldKind::Sequence { name: "Figure".into(), format: NumberFormat::Decimal },
        ] {
            assert_eq!(parse(&instruction(&kind), false), kind);
        }
        assert_eq!(parse(" PAGE   \\* MERGEFORMAT ", false), FieldKind::PageNumber { format: None, offset: 0 });
        assert!(matches!(parse("REF a \\h \\n", false), FieldKind::Custom { .. }));
        assert_eq!(hyperlink(r#"HYPERLINK "http://a.b/c" \l "x" \o "tip""#), Some(("http://a.b/c#x".into(), "tip".into())));
    }
}
