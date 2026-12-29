//! Style names: the identifiers of the model against the names OpenDocument programs use.

use rt_document::StyleKind;

/// OpenDocument name (as LibreOffice writes it), model identifier, kind.
const KNOWN: &[(&str, &str, StyleKind)] = &[
    ("Standard", "Normal", StyleKind::Paragraph),
    ("Heading_20_1", "Heading1", StyleKind::Paragraph),
    ("Heading_20_2", "Heading2", StyleKind::Paragraph),
    ("Heading_20_3", "Heading3", StyleKind::Paragraph),
    ("Heading_20_4", "Heading4", StyleKind::Paragraph),
    ("Heading_20_5", "Heading5", StyleKind::Paragraph),
    ("Heading_20_6", "Heading6", StyleKind::Paragraph),
    ("Heading_20_7", "Heading7", StyleKind::Paragraph),
    ("Heading_20_8", "Heading8", StyleKind::Paragraph),
    ("Heading_20_9", "Heading9", StyleKind::Paragraph),
    ("Title", "Title", StyleKind::Paragraph),
    ("Subtitle", "Subtitle", StyleKind::Paragraph),
    ("Quotations", "Quote", StyleKind::Paragraph),
    ("List_20_Paragraph", "ListParagraph", StyleKind::Paragraph),
    ("Caption", "Caption", StyleKind::Paragraph),
    ("Header", "Header", StyleKind::Paragraph),
    ("Footer", "Footer", StyleKind::Paragraph),
    ("Footnote", "FootnoteText", StyleKind::Paragraph),
    ("Preformatted_20_Text", "Code", StyleKind::Paragraph),
    ("Footnote_20_anchor", "FootnoteReference", StyleKind::Character),
    ("Strong_20_Emphasis", "Strong", StyleKind::Character),
    ("Emphasis", "Emphasis", StyleKind::Character),
    ("Internet_20_link", "Hyperlink", StyleKind::Character),
];

pub fn is_built_in(id: &str) -> bool {
    KNOWN.iter().any(|(_, known, _)| *known == id)
}

fn suffix(kind: StyleKind) -> &'static str {
    match kind {
        StyleKind::Paragraph => "~p",
        StyleKind::Character => "~c",
        StyleKind::Table => "~t",
    }
}

/// Identifier for a style of the file; `taken` tells which identifiers are used already.
pub fn identifier(name: &str, kind: StyleKind, taken: impl Fn(&str) -> bool) -> String {
    if let Some((_, id, _)) = KNOWN.iter().find(|(odf, _, k)| *odf == name && *k == kind) {
        return (*id).into();
    }
    let mut id = name.to_owned();
    while is_built_in(&id) || taken(&id) {
        id.push_str(suffix(kind));
    }
    id
}

/// Name in the file for an identifier of the model.
pub fn odf_name(id: &str, kind: StyleKind) -> String {
    if let Some((odf, _, _)) = KNOWN.iter().find(|(_, known, k)| *known == id && *k == kind) {
        return (*odf).into();
    }
    encode(plain_identifier(id, kind))
}

/// The identifier without the marks added to keep it unique.
pub fn plain_identifier(id: &str, kind: StyleKind) -> &str {
    let mut id = id;
    while let Some(shorter) = id.strip_suffix(suffix(kind)) {
        id = shorter;
    }
    id
}

/// Makes an XML name, writing other characters as `_hex_`.
pub fn encode(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_alphabetic() || c == '_' || (i > 0 && (c.is_ascii_digit() || c == '.' || c == '-')) {
            out.push(c)
        } else {
            out.push_str(&format!("_{:x}_", u32::from(c)))
        }
    }
    if out.is_empty() { "_".into() } else { out }
}

/// Undoes [`encode`].
pub fn decode(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(start) = rest.find('_') {
        let (before, after) = rest.split_at(start);
        out.push_str(before);
        let code = after.get(1..).and_then(|a| a.split_once('_'));
        let decoded = code.filter(|(hex, _)| !hex.is_empty() && hex.len() <= 6).and_then(|(hex, tail)| {
            let c = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).filter(|c| !c.is_control())?;
            Some((c, tail))
        });
        match decoded {
            Some((c, tail)) => {
                out.push(c);
                rest = tail
            }
            None => {
                out.push('_');
                rest = after.get(1..).unwrap_or_default()
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_both_ways() {
        assert_eq!(identifier("Heading_20_1", StyleKind::Paragraph, |_| false), "Heading1");
        assert_eq!(odf_name("Heading1", StyleKind::Paragraph), "Heading_20_1");
        let id = identifier("Caption", StyleKind::Character, |_| false);
        assert_eq!((id.as_str(), odf_name(&id, StyleKind::Character).as_str()), ("Caption~c", "Caption"));
        assert_eq!(decode(&encode("1. Été x")), "1. Été x");
        assert_eq!((encode("a b"), decode("a_20_b"), decode("a_b_")), ("a_20_b".into(), "a b".into(), "a_b_".into()));
    }
}
