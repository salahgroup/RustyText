//! HTML pages and clipboard fragments.
//!
//! Nothing is ever fetched: only `data:` pictures are embedded, any other picture becomes its alternative text.

mod blocks;
mod css;
mod objects;
mod read;
mod style_out;
#[cfg(test)]
mod tests;
mod write;

use crate::build;
use crate::text::{self, Encoding};
use rt_core::{Error, Result};
use rt_document::Document;

pub(crate) use objects::{data_url, safe_url};
pub use write::{write, write_fragment};

/// Reads a piece of HTML found inside another document, adding to it.
pub(crate) fn read_into(html: &str, doc: Document) -> Result<(Document, Vec<std::sync::Arc<rt_document::Block>>)> {
    read::parse_into(html, doc)
}

/// Most elements left open one inside another; the parser's cost grows with the square of this.
const MAX_NESTING: usize = 512;
const MAX_FORMATTING: usize = 64;
/// Most tags in one page.
const MAX_TAGS: usize = 1_000_000;

/// Reads an HTML file, in the encoding its byte order mark or `<meta>` announces.
pub fn read(bytes: &[u8]) -> Result<Document> {
    build::check_size(bytes)?;
    read::parse(&decode(bytes))
}

/// Reads HTML pasted from a page or an office suite, with or without the Windows clipboard header.
pub fn read_fragment(html: &str) -> Result<Document> {
    build::check_size(html.as_bytes())?;
    let start = if html.starts_with("Version:") { html.find('<').unwrap_or(html.len()) } else { 0 };
    read::parse(html.get(start..).unwrap_or_default())
}

fn decode(bytes: &[u8]) -> String {
    let (text, encoding, bom) = text::decode(bytes);
    if bom || matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be) {
        return text;
    }
    match declared(bytes) {
        Some(codec) if codec != encoding_rs::UTF_8 && codec.is_ascii_compatible() => {
            codec.decode_without_bom_handling(bytes).0.into_owned()
        }
        _ => text,
    }
}

/// The `charset` named near the top of the page.
fn declared(bytes: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    let head = bytes.get(..bytes.len().min(4096))?.to_ascii_lowercase();
    let at = head.windows(8).position(|w| w == b"charset=")? + 8;
    let label: Vec<u8> = head
        .get(at..)?
        .iter()
        .copied()
        .skip_while(|&b| b == b'"' || b == b'\'')
        .take_while(|&b| b.is_ascii_alphanumeric() || b"-_:".contains(&b))
        .collect();
    encoding_rs::Encoding::for_label(&label)
}

/// Refuses pages built to make the HTML parsing algorithm crawl, before parsing them.
fn check_nesting(html: &str) -> Result<()> {
    const BLOCKS: [&str; 14] =
        ["div", "span", "ul", "ol", "table", "blockquote", "section", "article", "dl", "object", "svg", "math", "template", "button"];
    const FORMATTING: [&str; 14] = ["a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u"];
    let (mut blocks, mut formatting, mut tags) = (0usize, 0usize, 0usize);
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        rest = rest.get(at + 1..).unwrap_or_default();
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.find("-->").and_then(|i| comment.get(i + 3..)).unwrap_or_default();
            continue;
        }
        let closing = rest.starts_with('/');
        let name: String = rest.chars().skip(usize::from(closing)).take_while(char::is_ascii_alphanumeric).take(12).collect();
        let name = name.to_ascii_lowercase();
        tags += 1;
        let count = if BLOCKS.contains(&name.as_str()) {
            &mut blocks
        } else if FORMATTING.contains(&name.as_str()) {
            &mut formatting
        } else {
            continue;
        };
        *count = if closing { count.saturating_sub(1) } else { *count + 1 };
        if blocks > MAX_NESTING || formatting > MAX_FORMATTING || tags > MAX_TAGS {
            return Err(Error::TooLarge("HTML nested too deeply".into()));
        }
    }
    if tags > MAX_TAGS {
        return Err(Error::TooLarge("too many HTML tags".into()));
    }
    Ok(())
}
