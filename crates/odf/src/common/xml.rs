//! A small XML tree with OpenDocument's usual prefixes, whatever prefixes the file uses.

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use rt_core::{Error, Result};

/// Deepest nesting accepted; every walk over the tree may recurse this far.
pub const MAX_DEPTH: usize = 128;
/// Most attributes on one element.
const MAX_ATTRIBUTES: usize = 1000;
/// Largest number of nodes accepted in one part.
const MAX_NODES: usize = 4_000_000;

/// Namespace URIs and the prefix used for each of them in names.
pub const NAMESPACES: &[(&str, &str)] = &[
    ("office", "urn:oasis:names:tc:opendocument:xmlns:office:1.0"),
    ("style", "urn:oasis:names:tc:opendocument:xmlns:style:1.0"),
    ("text", "urn:oasis:names:tc:opendocument:xmlns:text:1.0"),
    ("table", "urn:oasis:names:tc:opendocument:xmlns:table:1.0"),
    ("draw", "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"),
    ("fo", "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"),
    ("xlink", "http://www.w3.org/1999/xlink"),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("meta", "urn:oasis:names:tc:opendocument:xmlns:meta:1.0"),
    ("number", "urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0"),
    ("svg", "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"),
    ("chart", "urn:oasis:names:tc:opendocument:xmlns:chart:1.0"),
    ("dr3d", "urn:oasis:names:tc:opendocument:xmlns:dr3d:1.0"),
    ("form", "urn:oasis:names:tc:opendocument:xmlns:form:1.0"),
    ("script", "urn:oasis:names:tc:opendocument:xmlns:script:1.0"),
    ("config", "urn:oasis:names:tc:opendocument:xmlns:config:1.0"),
    ("manifest", "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"),
    ("math", "http://www.w3.org/1998/Math/MathML"),
    ("of", "urn:oasis:names:tc:opendocument:xmlns:of:1.2"),
    ("ooo", "http://openoffice.org/2004/office"),
    ("loext", "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0"),
    // Ours: what OpenDocument cannot say. Other programs ignore it.
    ("rt", "urn:rustytext:names:odf:1.0"),
];

/// The namespace of files saved before the program was renamed; read as `rt:`.
const FORMER: &str = "urn:rustoffice:names:odf:1.0";

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Element(Element),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), ..Self::default() }
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    pub fn set(&mut self, name: &str, value: impl Into<String>) {
        match self.attrs.iter_mut().find(|(k, _)| k == name) {
            Some(a) => a.1 = value.into(),
            None => self.attrs.push((name.into(), value.into())),
        }
    }
    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.set(name, value);
        self
    }
    /// Sets the attribute when there is a value.
    pub fn opt(mut self, name: &str, value: Option<impl Into<String>>) -> Self {
        if let Some(v) = value {
            self.set(name, v)
        }
        self
    }
    pub fn push(&mut self, child: Element) {
        self.children.push(Node::Element(child))
    }
    pub fn text_node(&mut self, text: &str) {
        match self.children.last_mut() {
            Some(Node::Text(t)) => t.push_str(text),
            _ => self.children.push(Node::Text(text.into())),
        }
    }
    /// True when it has neither attributes nor children.
    pub fn is_bare(&self) -> bool {
        self.attrs.is_empty() && self.children.is_empty()
    }
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }
    /// All the character data below, in order.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.collect_text(&mut out);
        out
    }
    fn collect_text(&self, out: &mut String) {
        for node in &self.children {
            match node {
                Node::Text(t) => out.push_str(t),
                Node::Element(e) => e.collect_text(out),
            }
        }
    }

    pub fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.name);
        for (k, v) in &self.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            escape(v, true, out);
            out.push('"');
        }
        if self.children.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        for node in &self.children {
            match node {
                Node::Text(t) => escape(t, false, out),
                Node::Element(e) => e.write(out),
            }
        }
        out.push_str("</");
        out.push_str(&self.name);
        out.push('>');
    }

    pub fn to_xml(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
}

/// Escapes for XML and drops the characters XML cannot hold.
fn escape(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\n' if attribute => out.push_str("&#10;"),
            '\t' if attribute => out.push_str("&#9;"),
            '\r' => out.push_str("&#13;"),
            '\t' | '\n' => out.push(c),
            c if c < ' ' || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
}

/// Parses one XML part. Document type declarations and unknown entities are refused.
pub fn parse(part: &str, bytes: &[u8]) -> Result<Element> {
    let text = std::str::from_utf8(bytes).map_err(|e| Error::invalid(part, e))?;
    let mut reader = Reader::from_str(text.strip_prefix('\u{FEFF}').unwrap_or(text));
    let mut parser = Parser { part, scope: Vec::new(), stack: vec![(Element::default(), 0)], nodes: 0 };
    loop {
        match reader.read_event().map_err(|e| Error::invalid(part, e))? {
            Event::Start(start) => parser.open(&start)?,
            Event::Empty(start) => {
                parser.open(&start)?;
                parser.close()?;
            }
            Event::End(_) => parser.close()?,
            Event::Text(t) => parser.text(&t.xml10_content())?,
            Event::CData(t) => parser.text(&t.xml10_content())?,
            Event::GeneralRef(r) => {
                let c = match r.resolve_char_ref().map_err(|e| Error::invalid(part, e))? {
                    Some(c) => c,
                    None => match &*r.xml10_content() {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "quot" => '"',
                        "apos" => '\'',
                        _ => return Err(Error::invalid(part, "unknown entity")),
                    },
                };
                parser.text(c.encode_utf8(&mut [0; 4]))?
            }
            // Old files name an external definition, which is never loaded. Declarations of their own are
            // the way to entity bombs.
            Event::DocType(t) if t.xml10_content().contains('[') => return Err(Error::invalid(part, "document type declarations")),
            Event::Eof => break,
            Event::DocType(_) | Event::Decl(_) | Event::PI(_) | Event::Comment(_) => {}
        }
    }
    let unfinished = || Error::invalid(part, "unfinished document");
    if parser.stack.len() != 1 {
        return Err(unfinished());
    }
    let (top, _) = parser.stack.pop().ok_or_else(unfinished)?;
    top.children
        .into_iter()
        .find_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
        .ok_or_else(unfinished)
}

/// Parses elements written by [`Element::write`], outside of their document.
pub fn parse_fragment(xml: &str) -> Result<Element> {
    let mut root = String::from("<rt:fragment");
    for (prefix, uri) in NAMESPACES {
        root.push_str(&format!(" xmlns:{prefix}=\"{uri}\""));
    }
    root.push('>');
    root.push_str(xml);
    root.push_str("</rt:fragment>");
    parse("fragment", root.as_bytes())
}

/// A prefix bound to a namespace; the usual prefix of the namespace is found once.
struct Binding {
    prefix: String,
    uri: String,
    usual: Option<&'static str>,
}

struct Parser<'a> {
    part: &'a str,
    /// Namespace prefixes of the file, innermost last.
    scope: Vec<Binding>,
    /// Open elements, each with the size of `scope` before it.
    stack: Vec<(Element, usize)>,
    nodes: usize,
}

impl Parser<'_> {
    fn count(&mut self) -> Result<()> {
        self.nodes += 1;
        if self.nodes > MAX_NODES { Err(Error::TooLarge(format!("{}: too many XML nodes", self.part))) } else { Ok(()) }
    }

    fn open(&mut self, start: &BytesStart<'_>) -> Result<()> {
        self.count()?;
        if self.stack.len() > MAX_DEPTH {
            return Err(Error::TooLarge(format!("{}: XML nested too deeply", self.part)));
        }
        let mark = self.scope.len();
        let mut raw: Vec<(String, String)> = Vec::new();
        // The check of the parser compares every pair, without bound: it is done below on a bounded number.
        for attr in start.attributes().with_checks(false) {
            let attr = attr.map_err(|e| Error::invalid(self.part, e))?;
            let value = attr.normalized_value(XmlVersion::Implicit1_0).map_err(|e| Error::invalid(self.part, e))?.into_owned();
            let key: &str = attr.key.as_ref();
            match key.strip_prefix("xmlns:") {
                Some(prefix) => self.bind(prefix, value)?,
                None if key == "xmlns" => self.bind("", value)?,
                None => {
                    self.count()?;
                    if raw.len() >= MAX_ATTRIBUTES {
                        return Err(Error::TooLarge(format!("{}: too many attributes", self.part)));
                    }
                    if raw.iter().any(|(k, _)| k == key) {
                        return Err(Error::invalid(self.part, "duplicated attribute"));
                    }
                    raw.push((key.to_owned(), value))
                }
            }
        }
        let mut foreign = Vec::new();
        let qualified = start.name();
        let name = self.resolve(qualified.as_ref(), true, &mut foreign).unwrap_or_else(|| qualified.as_ref().to_owned());
        let mut attrs = raw;
        for (key, _) in &mut attrs {
            if let Some(usual) = self.resolve(key, false, &mut foreign) {
                *key = usual
            }
        }
        for (key, uri) in foreign {
            if !attrs.iter().any(|(k, _)| *k == key) {
                attrs.push((key, uri))
            }
        }
        self.stack.push((Element { name, attrs, children: Vec::new() }, mark));
        Ok(())
    }

    fn bind(&mut self, prefix: &str, uri: String) -> Result<()> {
        if self.scope.len() >= MAX_ATTRIBUTES {
            return Err(Error::TooLarge(format!("{}: too many namespaces", self.part)));
        }
        let usual = NAMESPACES.iter().find(|(_, u)| *u == uri).map(|(p, _)| *p).or_else(|| (uri == FORMER).then_some("rt"));
        self.scope.push(Binding { prefix: prefix.into(), uri, usual });
        Ok(())
    }

    /// Name with the usual prefix, when it differs from the one written. A foreign namespace keeps its
    /// prefix and is declared again.
    fn resolve(&self, qualified: &str, element: bool, foreign: &mut Vec<(String, String)>) -> Option<String> {
        let (prefix, local) = match qualified.split_once(':') {
            Some(p) => p,
            None if element => ("", qualified),
            None => return None,
        };
        let binding = self.scope.iter().rev().find(|b| b.prefix == prefix)?;
        match binding.usual {
            Some(usual) if usual == prefix => None,
            Some(usual) => Some(format!("{usual}:{local}")),
            None if prefix.is_empty() => Some(local.to_owned()),
            None => {
                foreign.push((format!("xmlns:{prefix}"), binding.uri.clone()));
                None
            }
        }
    }

    fn close(&mut self) -> Result<()> {
        if self.stack.len() < 2 {
            return Err(Error::invalid(self.part, "unexpected end tag"));
        }
        if let Some((element, mark)) = self.stack.pop() {
            self.scope.truncate(mark);
            if let Some((parent, _)) = self.stack.last_mut() {
                parent.push(element)
            }
        }
        Ok(())
    }

    fn text(&mut self, text: &str) -> Result<()> {
        self.count()?;
        if self.stack.len() > 1
            && let Some((parent, _)) = self.stack.last_mut()
        {
            parent.text_node(text)
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_former_namespace_is_still_read() {
        let xml = r#"<a xmlns:ro="urn:rustoffice:names:odf:1.0" ro:shading="x"/>"#;
        let root = parse("test", xml.as_bytes()).ok();
        assert_eq!(root.as_ref().and_then(|r| r.attr("rt:shading")), Some("x"));
    }

    #[test]
    fn prefixes_become_the_usual_ones() {
        let xml =
            br#"<a:p xmlns:a="urn:oasis:names:tc:opendocument:xmlns:text:1.0" a:style-name="x&amp;y">1 &lt; 2&#x21;<![CDATA[<]]></a:p>"#;
        let e = parse("t", xml).unwrap_or_default();
        assert_eq!((e.name.as_str(), e.attr("text:style-name"), e.text().as_str()), ("text:p", Some("x&y"), "1 < 2!<"));
        assert_eq!(parse_fragment(&e.to_xml()).ok().and_then(|f| f.elements().next().cloned()), Some(e));
    }

    #[test]
    fn hostile_xml_is_refused() {
        let bomb = br#"<!DOCTYPE a [<!ENTITY x "xxxxxxxxxx">]><a>&x;</a>"#;
        assert!(matches!(parse("t", bomb), Err(Error::Invalid { .. })));
        assert!(matches!(parse("t", b"<a>&nope;</a>"), Err(Error::Invalid { .. })));
        let deep = "<a>".repeat(100_000);
        assert!(matches!(parse("t", deep.as_bytes()), Err(Error::TooLarge(_))));
        assert!(parse("t", b"<a><b></a>").is_err() && parse("t", b"<a>").is_err() && parse("t", b"").is_err());
    }
}
