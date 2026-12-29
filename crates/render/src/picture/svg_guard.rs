//! Refuses SVG whose nesting or references would overflow the stack or grow without end when expanded.

use resvg::usvg::roxmltree::{Document, Node, ParsingOptions};
use std::collections::HashMap;

const MAX_NESTING: usize = 96;
const MAX_REFERENCE_DEPTH: usize = 32;
const MAX_EXPANDED: usize = 1_000_000;

pub(super) fn is_reasonable(text: &str) -> bool {
    // Entities can hide any structure from the checks below.
    if text.contains("<!ENTITY") || nesting(text) > MAX_NESTING {
        return false;
    }
    let options = ParsingOptions { allow_dtd: true, nodes_limit: 200_000, ..ParsingOptions::default() };
    let Ok(document) = Document::parse_with_options(text, options) else { return false };
    let ids: HashMap<&str, Node<'_, '_>> = document.descendants().filter_map(|n| Some((n.attribute("id")?, n))).collect();
    let mut budget = MAX_EXPANDED;
    expands_within(document.root_element(), &ids, 0, &mut budget)
}

/// Deepest element nesting, counted before parsing because the parser recurses on it.
fn nesting(text: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0usize);
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let skip = [("<!--", "-->"), ("<![CDATA[", "]]>")].iter().find(|(open, _)| rest.starts_with(open));
        if let Some((_, close)) = skip {
            rest = rest.find(close).map_or("", |end| &rest[end..]);
            continue;
        }
        let end = tag_end(rest);
        let tag = &rest[..end];
        if tag.starts_with("</") {
            depth = depth.saturating_sub(1);
        } else if !tag.starts_with("<?") && !tag.starts_with("<!") && !tag.ends_with("/>") {
            depth += 1;
            deepest = deepest.max(depth);
        }
        rest = &rest[end.max(1)..];
    }
    deepest
}

/// Length of the tag at the start of `text`, `>` inside quotes not ending it.
fn tag_end(text: &str) -> usize {
    let mut quote = None;
    for (i, c) in text.bytes().enumerate() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == b'"' || c == b'\'' => quote = Some(c),
            None if c == b'>' => return i + 1,
            None => {}
        }
    }
    text.len()
}

fn expands_within(node: Node<'_, '_>, ids: &HashMap<&str, Node<'_, '_>>, depth: usize, budget: &mut usize) -> bool {
    for element in node.descendants().filter(Node::is_element) {
        let Some(left) = budget.checked_sub(1) else { return false };
        *budget = left;
        for attribute in element.attributes() {
            let value = attribute.value();
            let direct = (attribute.name() == "href").then(|| value.strip_prefix('#')).flatten();
            let through_url = value.split("url(").skip(1).filter_map(|v| {
                let v = v.trim_start_matches(['"', '\'', ' ']).strip_prefix('#')?;
                v.split([')', '"', '\'', ' ']).next()
            });
            for target in direct.into_iter().chain(through_url) {
                if let Some(&target) = ids.get(target)
                    && (depth >= MAX_REFERENCE_DEPTH || !expands_within(target, ids, depth + 1, budget))
                {
                    return false;
                }
            }
        }
    }
    true
}
