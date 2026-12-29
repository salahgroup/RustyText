//! Office Open XML: `.docx`, `.dotx` and `.docm` (macros are kept, never run).
//!
//! [`opc`], [`xml`] and [`drawingml`] know nothing about text and also serve spreadsheets and presentations.

mod crypto;
pub mod drawingml;
mod fields;
mod keep;
mod names;
pub mod opc;
mod position;
mod read;
mod values;
mod write;
pub mod xml;

use rt_core::{Error, Result};
use rt_document::Document;

pub use crypto::{decrypt, is_compound_file};

/// Reads a `.docx`, `.dotx` or `.docm`; an encrypted file gives [`Error::PasswordRequired`].
pub fn read(bytes: &[u8]) -> Result<Document> {
    read_with_losses(bytes).map(|(document, _)| document)
}

/// Reads a file that may be protected by `password`.
pub fn read_with_password(bytes: &[u8], password: &str) -> Result<Document> {
    if is_compound_file(bytes) { read(&decrypt(bytes, password)?) } else { read(bytes) }
}

/// Like [`read`], and lists what the file holds that saving would not keep.
pub fn read_with_losses(bytes: &[u8]) -> Result<(Document, Vec<String>)> {
    if is_compound_file(bytes) {
        return Err(Error::PasswordRequired);
    }
    read::read_package(bytes)
}

/// Writes a transitional `.docx`, or what the document was read from: `.dotx` or `.docm`.
pub fn write(doc: &Document) -> Result<Vec<u8>> {
    write::write_package(doc, None)
}

/// Writes the kind of file `extension` announces: `docm`, `dotx`, `dotm`, or else a plain `.docx`.
/// Word refuses a file whose content and extension disagree; only `docm` and `dotm` keep macros.
pub fn write_as(doc: &Document, extension: &str) -> Result<Vec<u8>> {
    write::write_package(doc, Some(&extension.to_ascii_lowercase()))
}
