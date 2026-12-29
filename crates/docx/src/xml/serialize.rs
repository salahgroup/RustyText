use super::{Element, NAMESPACES, Node, namespace_uri, parse};
use rt_core::Result;
use std::collections::BTreeSet;

fn escape(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\t' | '\n' | '\r' if attribute => out.push_str(&format!("&#{};", c as u32)),
            '\r' => out.push_str("&#13;"),
            // Characters XML 1.0 cannot hold at all.
            '\t' | '\n' => out.push(c),
            '\0'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
}

fn write(element: &Element, out: &mut String) {
    out.push('<');
    out.push_str(&element.name);
    for (key, value) in &element.attrs {
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        escape(value, true, out);
        out.push('"');
    }
    if element.children.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for child in &element.children {
        match child {
            Node::Element(e) => write(e, out),
            Node::Text(t) => escape(t, false, out),
        }
    }
    out.push_str("</");
    out.push_str(&element.name);
    out.push('>');
}

fn prefixes<'a>(element: &'a Element, out: &mut BTreeSet<&'a str>) {
    let names = std::iter::once(&element.name).chain(element.attrs.iter().map(|(k, _)| k));
    out.extend(names.filter_map(|n| n.split_once(':').map(|(p, _)| p)));
    element.elements().for_each(|e| prefixes(e, out));
}

/// Word refuses a part using its newer namespaces without saying an older reader may skip them.
fn ignore_extensions(root: &mut Element, used: &BTreeSet<&str>) {
    if !root.name.starts_with("w:") {
        return;
    }
    let listed = root.attr("mc:Ignorable").unwrap_or_default().to_owned();
    let mut list: Vec<&str> = listed.split_whitespace().collect();
    list.extend(["w14", "w15", "wp14"].into_iter().filter(|p| used.contains(p) && !listed.split_whitespace().any(|l| l == *p)));
    if list.is_empty() {
        return;
    }
    let value = list.join(" ");
    match root.attrs.iter_mut().find(|a| a.0 == "mc:Ignorable") {
        Some(a) => a.1 = value,
        None => root.attrs.push(("mc:Ignorable".into(), value)),
    }
}

/// A whole part. `root` gets the declarations of every prefix used below it.
pub fn document(mut root: Element) -> Vec<u8> {
    let mut found = BTreeSet::new();
    prefixes(&root, &mut found);
    let names: BTreeSet<String> = found.into_iter().map(str::to_owned).collect();
    let mut used: BTreeSet<&str> = names.iter().map(String::as_str).collect();
    ignore_extensions(&mut root, &used);
    if root.attr("mc:Ignorable").is_some() {
        used.insert("mc");
    }
    // `mc:Ignorable` names prefixes that must be declared even when unused.
    let ignorable: Vec<String> = root.attr("mc:Ignorable").map(|v| v.split(' ').map(str::to_owned).collect()).unwrap_or_default();
    used.extend(ignorable.iter().map(String::as_str));
    let declarations: Vec<(String, String)> =
        NAMESPACES.iter().filter(|(p, _)| *p != "xml" && used.contains(p)).map(|(p, u)| (format!("xmlns:{p}"), (*u).to_owned())).collect();
    root.attrs.splice(0..0, declarations);
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    write(&root, &mut out);
    out.into_bytes()
}

/// A self-contained piece of XML: it declares every known namespace it uses, so it can be moved around.
pub fn fragment(element: &Element, unknown: &[(String, String)]) -> String {
    let mut used = BTreeSet::new();
    prefixes(element, &mut used);
    let mut copy = element.clone();
    for p in used {
        let key = format!("xmlns:{p}");
        if copy.attr(&key).is_some() || p == "xml" || p == "xmlns" {
            continue;
        }
        let uri = namespace_uri(p).map(str::to_owned).or_else(|| unknown.iter().find(|(k, _)| *k == key).map(|(_, u)| u.clone()));
        if let Some(uri) = uri {
            copy.attrs.push((key, uri));
        }
    }
    let mut out = String::new();
    write(&copy, &mut out);
    out
}

/// Reads a [`fragment`] back, dropping the declarations of known namespaces.
pub fn parse_fragment(xml: &str) -> Result<Element> {
    parse(xml.as_bytes(), "kept fragment")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fragment_round_trips() {
        let e = Element::new("m:oMath").with("w:val", "a\"<\n").child_el(Element::new("m:r").text_node("x < y & z"));
        let back = parse_fragment(&fragment(&e, &[])).unwrap_or_default();
        assert_eq!(back, e);
    }
}
