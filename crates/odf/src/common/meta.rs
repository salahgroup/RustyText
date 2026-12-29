//! `meta.xml` to [`Metadata`] and back.

use crate::common::xml::Element;
use rt_document::Metadata;

type Field = fn(&mut Metadata) -> &mut String;
const FIELDS: [(&str, Field); 7] = [
    ("dc:title", |m| &mut m.title),
    ("dc:subject", |m| &mut m.subject),
    ("dc:description", |m| &mut m.description),
    ("meta:initial-creator", |m| &mut m.author),
    ("dc:creator", |m| &mut m.last_author),
    ("meta:creation-date", |m| &mut m.created),
    ("dc:date", |m| &mut m.modified),
];

/// Reads the `office:meta` element.
pub fn read(meta: &Element) -> Metadata {
    let mut m = Metadata::default();
    for e in meta.elements() {
        let text = e.text();
        match e.name.as_str() {
            "meta:keyword" => m.keywords.push(text),
            "meta:editing-cycles" => m.revision = text.trim().parse().unwrap_or(0),
            "meta:editing-duration" => m.editing_minutes = minutes(&text),
            "meta:user-defined" => {
                if let Some(name) = e.attr("meta:name") {
                    m.custom.insert(name.to_owned(), text);
                }
            }
            name => {
                if let Some((_, field)) = FIELDS.iter().find(|(n, _)| *n == name) {
                    *field(&mut m) = text
                }
            }
        }
    }
    m
}

/// Minutes of an ISO 8601 duration such as `P1DT2H3M4S`.
fn minutes(text: &str) -> u32 {
    let (mut total, mut digits, mut time) = (0u64, String::new(), false);
    for c in text.chars() {
        let value: u64 = digits.parse().unwrap_or(0);
        match c {
            '0'..='9' => {
                digits.push(c);
                continue;
            }
            'T' => time = true,
            'D' => total = total.saturating_add(value.saturating_mul(1440)),
            'H' if time => total = total.saturating_add(value.saturating_mul(60)),
            'M' if time => total = total.saturating_add(value),
            _ => {}
        }
        digits.clear();
    }
    u32::try_from(total).unwrap_or(u32::MAX)
}

/// The `office:meta` element.
pub fn write(m: &Metadata) -> Element {
    let mut meta = Element::new("office:meta");
    let mut add = |name: &str, text: &str| {
        let mut e = Element::new(name);
        e.text_node(text);
        meta.push(e)
    };
    add("meta:generator", "RustyText");
    let mut copy = m.clone();
    for (name, field) in FIELDS {
        let value = field(&mut copy);
        if !value.is_empty() {
            add(name, value)
        }
    }
    m.keywords.iter().for_each(|k| add("meta:keyword", k));
    if m.revision != 0 {
        add("meta:editing-cycles", &m.revision.to_string())
    }
    if m.editing_minutes != 0 {
        add("meta:editing-duration", &format!("PT{}H{}M0S", m.editing_minutes / 60, m.editing_minutes % 60))
    }
    // `rt:` entries are notes of the importers, not properties of the document.
    for (name, value) in m.custom.iter().filter(|(name, _)| !name.starts_with("rt:")) {
        let mut e = Element::new("meta:user-defined").with("meta:name", name.as_str());
        e.text_node(value);
        meta.push(e)
    }
    meta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_round_trips() {
        let m = Metadata {
            title: "T".into(),
            author: "A".into(),
            keywords: vec!["k".into(), "l".into()],
            editing_minutes: 125,
            revision: 3,
            custom: [("x".to_owned(), "y".to_owned())].into(),
            ..Metadata::default()
        };
        assert_eq!(read(&write(&m)), m);
        assert_eq!(minutes("P1DT1H1M59S"), 1501);
        assert_eq!(minutes("P99999999999999999999D"), 0);
    }
}
