//! A small bounded XML tree with canonical namespace prefixes, shared by every OOXML format.

mod ns;
mod parse;
mod serialize;

pub use ns::{NAMESPACES, namespace_uri};
pub use parse::parse;
pub(crate) use parse::{Budget, parse_with};
pub use serialize::{document, fragment, parse_fragment};

/// A child of an element.
#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Element(Element),
    Text(String),
}

/// An element whose names use the prefixes of [`NAMESPACES`], whatever the file used.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    /// An empty element.
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Self::default() }
    }

    /// Adds an attribute.
    pub fn with(mut self, key: &str, value: impl ToString) -> Self {
        self.attrs.push((key.into(), value.to_string()));
        self
    }

    /// Adds a child element.
    pub fn child_el(mut self, child: Element) -> Self {
        self.push(child);
        self
    }

    /// Adds a text child.
    pub fn text_node(mut self, text: impl Into<String>) -> Self {
        self.children.push(Node::Text(text.into()));
        self
    }

    /// Appends a child element.
    pub fn push(&mut self, child: Element) {
        self.children.push(Node::Element(child));
    }

    /// Appends the child only if it has attributes or children.
    pub fn push_used(&mut self, child: Element) {
        if !child.attrs.is_empty() || !child.children.is_empty() {
            self.push(child);
        }
    }

    /// Value of an attribute by its canonical name.
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// The `w:val` attribute.
    pub fn val(&self) -> Option<&str> {
        self.attr("w:val")
    }

    /// Child elements in order.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// First child of that name.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }

    /// `w:val` of the first child of that name.
    pub fn child_val(&self, name: &str) -> Option<&str> {
        self.child(name)?.val()
    }

    /// Follows a chain of first children.
    pub fn path(&self, names: &[&str]) -> Option<&Element> {
        names.iter().try_fold(self, |e, n| e.child(n))
    }

    /// First descendant of that name, this element included.
    pub fn find(&self, name: &str) -> Option<&Element> {
        if self.name == name {
            return Some(self);
        }
        self.elements().find_map(|e| e.find(name))
    }

    /// Text directly inside the element.
    pub fn text(&self) -> String {
        self.children.iter().filter_map(|n| if let Node::Text(t) = n { Some(t.as_str()) } else { None }).collect()
    }
}
