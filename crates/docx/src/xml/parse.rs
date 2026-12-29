use super::{Element, Node, ns};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use rt_core::{Error, Result};
use std::borrow::Cow;

const MAX_DEPTH: usize = 256;
const MAX_ATTRS: usize = 256;

/// Number of nodes a whole file may still create.
pub(crate) struct Budget(pub usize);

impl Default for Budget {
    fn default() -> Self {
        Self(4_000_000)
    }
}

impl Budget {
    fn take(&mut self) -> Result<()> {
        self.0 = self.0.checked_sub(1).ok_or_else(|| Error::TooLarge("too many XML nodes".into()))?;
        Ok(())
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16, part: &str) -> Result<String> {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| unit([c[0], c[1]])).collect();
    String::from_utf16(&units).map_err(|e| Error::invalid(part, e))
}

/// UTF-8 text of a part, converting UTF-16 when a byte order mark says so.
fn decode<'a>(bytes: &'a [u8], part: &str) -> Result<Cow<'a, str>> {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes, part).map(Cow::Owned),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes, part).map(Cow::Owned),
        _ => {
            let rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            std::str::from_utf8(rest).map(Cow::Borrowed).map_err(|e| Error::invalid(part, e))
        }
    }
}

/// Parses one part into its root element.
pub fn parse(bytes: &[u8], part: &str) -> Result<Element> {
    parse_with(bytes, part, &mut Budget::default())
}

#[derive(Default)]
struct Scope {
    /// Prefix in the file, canonical prefix; the last binding wins.
    bindings: Vec<(String, String)>,
    marks: Vec<usize>,
}

impl Scope {
    fn resolve<'a>(&'a self, prefix: &'a str) -> &'a str {
        if prefix == "xml" {
            return "xml";
        }
        self.bindings.iter().rev().find(|(p, _)| p == prefix).map_or(prefix, |(_, c)| c)
    }

    fn name(&self, raw: &str, is_attr: bool) -> String {
        let (prefix, local) = raw.split_once(':').unwrap_or(("", raw));
        let prefix = if is_attr && !raw.contains(':') { "" } else { self.resolve(prefix) };
        if prefix.is_empty() { local.to_owned() } else { format!("{prefix}:{local}") }
    }
}

fn attributes(start: &BytesStart, part: &str) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    // The duplicate check of the library is quadratic, hostile files would use that.
    for attr in start.attributes().with_checks(false) {
        let attr = attr.map_err(|e| Error::invalid(part, e))?;
        if out.len() == MAX_ATTRS {
            return Err(Error::TooLarge(format!("too many attributes in {part}")));
        }
        let value = attr.normalized_value(XmlVersion::Implicit1_0).map_err(|e| Error::invalid(part, e))?;
        out.push((attr.key.0.to_owned(), value.into_owned()));
    }
    Ok(out)
}

fn open(start: &BytesStart, scope: &mut Scope, part: &str) -> Result<Element> {
    let raw = attributes(start, part)?;
    scope.marks.push(scope.bindings.len());
    let mut kept = Vec::new();
    for (key, value) in &raw {
        let prefix = match key.strip_prefix("xmlns") {
            Some("") => "",
            Some(rest) => match rest.strip_prefix(':') {
                Some(p) => p,
                None => continue,
            },
            None => continue,
        };
        let canonical = match ns::prefix_of(value) {
            Some(c) => c.to_owned(),
            None => {
                // An unknown namespace keeps its prefix, unless that would pass for a known one.
                let clash = ns::namespace_uri(prefix).is_some();
                let p = if clash { format!("{prefix}_x") } else { prefix.to_owned() };
                let name = if p.is_empty() { "xmlns".to_owned() } else { format!("xmlns:{p}") };
                kept.push((name, value.clone()));
                p
            }
        };
        scope.bindings.push((prefix.to_owned(), canonical));
        if scope.bindings.len() > 1024 {
            return Err(Error::TooLarge(format!("too many namespaces in {part}")));
        }
    }
    let mut element = Element::new(scope.name(start.name().0, false));
    element.attrs = kept;
    for (key, value) in raw {
        if key != "xmlns" && !key.starts_with("xmlns:") {
            element.attrs.push((scope.name(&key, true), value));
        }
    }
    Ok(element)
}

fn add_text(stack: &mut [Element], text: &str, budget: &mut Budget) -> Result<()> {
    let Some(top) = stack.last_mut() else { return Ok(()) };
    if let Some(Node::Text(t)) = top.children.last_mut() {
        t.push_str(text);
    } else if !text.is_empty() {
        budget.take()?;
        top.children.push(Node::Text(text.to_owned()));
    }
    Ok(())
}

/// Only elements that hold character data keep blank text.
fn close(mut element: Element) -> Element {
    let has_element = element.children.iter().any(|n| matches!(n, Node::Element(_)));
    if has_element {
        element.children.retain(|n| !matches!(n, Node::Text(t) if t.trim().is_empty()));
    }
    element
}

/// Parses with a node budget shared between the parts of a file.
pub(crate) fn parse_with(bytes: &[u8], part: &str, budget: &mut Budget) -> Result<Element> {
    let text = decode(bytes, part)?;
    let mut reader = Reader::from_str(&text);
    let (mut scope, mut stack, mut root) = (Scope::default(), Vec::<Element>::new(), None);
    loop {
        let event = reader.read_event().map_err(|e| Error::invalid(part, e))?;
        let finished = match event {
            Event::Start(s) => {
                if stack.len() >= MAX_DEPTH {
                    return Err(Error::TooLarge(format!("XML nested too deeply in {part}")));
                }
                budget.take()?;
                stack.push(open(&s, &mut scope, part)?);
                None
            }
            Event::Empty(s) => {
                budget.take()?;
                let element = open(&s, &mut scope, part)?;
                Some(element)
            }
            Event::End(_) => Some(close(stack.pop().ok_or_else(|| Error::invalid(part, "unexpected end tag"))?)),
            Event::Text(t) => {
                add_text(&mut stack, &t.xml10_content(), budget)?;
                None
            }
            Event::CData(t) => {
                add_text(&mut stack, &t.xml10_content(), budget)?;
                None
            }
            Event::GeneralRef(r) => {
                let c = r.resolve_char_ref().map_err(|e| Error::invalid(part, e))?;
                let c = c.or_else(|| match &*r.into_inner() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => None,
                });
                let c = c.ok_or_else(|| Error::invalid(part, "unknown entity"))?;
                add_text(&mut stack, c.encode_utf8(&mut [0; 4]), budget)?;
                None
            }
            // Entity definitions are how XML bombs are made; OOXML never needs them.
            Event::DocType(_) => return Err(Error::invalid(part, "DTD not allowed")),
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) => None,
        };
        if let Some(element) = finished {
            if let Some(mark) = scope.marks.pop() {
                scope.bindings.truncate(mark);
            }
            match stack.last_mut() {
                Some(parent) => parent.push(element),
                None => root = Some(element),
            }
        }
    }
    if !stack.is_empty() {
        return Err(Error::invalid(part, "truncated XML"));
    }
    root.ok_or_else(|| Error::invalid(part, "no root element"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_become_canonical() {
        let xml = br#"<x:document xmlns:x="http://purl.oclc.org/ooxml/wordprocessingml/main" xmlns:z="urn:other"><x:t x:val="a&amp;b&#233;">  </x:t><z:q/></x:document>"#;
        let root = parse(xml, "p").unwrap_or_default();
        assert_eq!(root.name, "w:document");
        assert_eq!(root.child("w:t").and_then(|t| t.val()), Some("a&bé"));
        assert_eq!(root.child("w:t").map(Element::text).as_deref(), Some("  "));
        assert!(root.child("z:q").is_some());
    }

    #[test]
    fn hostile_xml_is_refused() {
        let deep = "<a>".repeat(100_000);
        assert!(matches!(parse(deep.as_bytes(), "p"), Err(Error::TooLarge(_))));
        assert!(parse(b"<!DOCTYPE a [<!ENTITY b \"c\">]><a>&b;</a>", "p").is_err());
        assert!(parse(b"<a><b></a>", "p").is_err());
        assert!(parse(b"<a>", "p").is_err());
        assert!(matches!(parse_with(b"<a><b/><b/></a>", "p", &mut Budget(2)), Err(Error::TooLarge(_))));
    }
}
