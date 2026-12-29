//! Open Packaging Conventions: the ZIP container, content types and relationships of every OOXML format.

mod read;
mod write;

use std::collections::{BTreeMap, HashMap};

/// A link from a part (or the package) to another part or to an address.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Relationship {
    pub id: String,
    pub kind: String,
    /// Part name without leading slash, or the address when `external`.
    pub target: String,
    pub external: bool,
}

impl Relationship {
    /// Last segment of the type URI, the same for transitional and strict files.
    pub fn short_kind(&self) -> &str {
        self.kind.rsplit('/').next().unwrap_or_default()
    }
}

/// The relationships of one part, found by identifier or by what they point to.
#[derive(Default, Debug)]
pub struct Relationships {
    list: Vec<Relationship>,
    ids: HashMap<String, usize>,
    targets: HashMap<(String, String, bool), usize>,
}

impl Relationships {
    pub fn get(&self, id: &str) -> Option<&Relationship> {
        self.ids.get(id).and_then(|i| self.list.get(*i))
    }

    pub fn all(&self) -> &[Relationship] {
        &self.list
    }

    pub fn push(&mut self, r: Relationship) {
        self.ids.entry(r.id.clone()).or_insert(self.list.len());
        self.targets.entry((r.kind.clone(), r.target.clone(), r.external)).or_insert(self.list.len());
        self.list.push(r);
    }

    /// Identifier of the relationship to `target`, created if there is none.
    pub fn relate(&mut self, kind: &str, target: &str, external: bool) -> String {
        if let Some(r) = self.targets.get(&(kind.into(), target.into(), external)).and_then(|i| self.list.get(*i)) {
            return r.id.clone();
        }
        let id = format!("rId{}", self.list.len() + 1);
        self.push(Relationship { id: id.clone(), kind: kind.into(), target: target.into(), external });
        id
    }
}

impl FromIterator<Relationship> for Relationships {
    fn from_iter<I: IntoIterator<Item = Relationship>>(items: I) -> Self {
        let mut out = Self::default();
        items.into_iter().for_each(|r| out.push(r));
        out
    }
}

/// The parts of a package, by name without leading slash.
#[derive(Default, Debug)]
pub struct Package {
    pub parts: BTreeMap<String, Vec<u8>>,
    types: ContentTypes,
}

#[derive(Default, Debug)]
struct ContentTypes {
    defaults: BTreeMap<String, String>,
    overrides: BTreeMap<String, String>,
}

/// Name of the relationships part of `part`; the empty name is the package itself.
pub fn rels_name(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// Resolves a relationship target against the part that holds it.
pub fn resolve_target(source: &str, target: &str) -> String {
    let mut path: Vec<&str> = Vec::new();
    if !target.starts_with('/') {
        path.extend(source.split('/'));
        path.pop();
    }
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            s => path.push(s),
        }
    }
    path.join("/")
}

/// Target to write in the relationships of `source` for the part `target`.
pub fn relative_target(source: &str, target: &str) -> String {
    match source.rsplit_once('/') {
        Some((dir, _)) => target.strip_prefix(dir).and_then(|t| t.strip_prefix('/')).map_or_else(|| format!("/{target}"), str::to_owned),
        None => target.to_owned(),
    }
}

impl Package {
    /// Content type of a part, empty when undeclared.
    pub fn content_type(&self, part: &str) -> &str {
        let extension = part.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        self.types.overrides.get(part).or_else(|| self.types.defaults.get(&extension)).map_or("", String::as_str)
    }

    /// Adds a part and declares its type.
    pub fn add(&mut self, name: &str, content_type: &str, bytes: Vec<u8>) {
        if !content_type.is_empty() {
            self.types.overrides.insert(name.to_owned(), content_type.to_owned());
        }
        self.parts.insert(name.to_owned(), bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_resolve_both_ways() {
        assert_eq!(resolve_target("word/document.xml", "media/a.png"), "word/media/a.png");
        assert_eq!(resolve_target("word/document.xml", "../customXml/item1.xml"), "customXml/item1.xml");
        assert_eq!(resolve_target("word/document.xml", "/word/a.xml"), "word/a.xml");
        assert_eq!(resolve_target("a.xml", "../../../x"), "x");
        assert_eq!(relative_target("word/document.xml", "word/media/a.png"), "media/a.png");
        assert_eq!(relative_target("word/document.xml", "customXml/i.xml"), "/customXml/i.xml");
        assert_eq!(rels_name(""), "_rels/.rels");
        assert_eq!(rels_name("word/document.xml"), "word/_rels/document.xml.rels");
    }
}
