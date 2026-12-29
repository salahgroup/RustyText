//! OpenDocument: `.odt`, `.ott` and `.fodt`.

mod common;
mod text;

use common::package::{MAX_MEMBER, Package};
use common::{crypto, xml};
use rt_core::{Error, Result};
use rt_document::Document;
use text::read::{Parts, document};
use text::write::Kind;

const ZIP: &[u8] = b"PK";

/// Reads a text document; an encrypted one gives [`Error::PasswordRequired`].
pub fn read(bytes: &[u8]) -> Result<Document> {
    open(bytes, None)
}

/// Reads a text document protected by a password.
pub fn read_with_password(bytes: &[u8], password: &str) -> Result<Document> {
    open(bytes, Some(password))
}

fn open(bytes: &[u8], password: Option<&str>) -> Result<Document> {
    if !bytes.starts_with(ZIP) {
        if bytes.len() as u64 > MAX_MEMBER {
            return Err(Error::TooLarge("flat document".into()));
        }
        let root = xml::parse("document", bytes)?;
        if root.name != "office:document" {
            return Err(Error::Unsupported("not an OpenDocument file".into()));
        }
        let parts = Parts { content: root, styles: None, meta: None, settings: None };
        return document(parts, &Default::default());
    }
    let package = crypto::open(bytes, password)?;
    let part = |name: &str| package.get(name).map(|b| xml::parse(name, b)).transpose();
    let content = match part("content.xml")? {
        Some(content) => content,
        // A template may hold styles only.
        None if is_text(&package) => xml::parse_fragment("<office:body><office:text/></office:body>")?,
        None => return Err(Error::invalid("content.xml", "missing")),
    };
    let parts = Parts { content, styles: part("styles.xml")?, meta: part("meta.xml")?, settings: part("settings.xml")? };
    document(parts, &package)
}

fn is_text(package: &Package) -> bool {
    package.get("mimetype").is_some_and(|m| m.starts_with(b"application/vnd.oasis.opendocument.text"))
}

/// Writes an `.odt` package.
pub fn write(doc: &Document) -> Result<Vec<u8>> {
    text::write::document(doc, Kind::Text)
}

/// Writes an `.ott` template.
pub fn write_template(doc: &Document) -> Result<Vec<u8>> {
    text::write::document(doc, Kind::Template)
}

/// Writes a flat `.fodt` document.
pub fn write_flat(doc: &Document) -> Result<Vec<u8>> {
    text::write::document(doc, Kind::Flat)
}
