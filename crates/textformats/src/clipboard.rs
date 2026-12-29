//! What a selection puts on the clipboard, and what is taken from it.

use crate::{html, rtf, text};
use rt_core::Result;
use rt_document::Document;

/// The three forms applications exchange.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clipboard {
    pub rtf: Option<Vec<u8>>,
    pub html: Option<String>,
    pub text: Option<String>,
}

/// Offers a fragment (a document holding only the selection) in every form.
pub fn copy(fragment: &Document) -> Result<Clipboard> {
    Ok(Clipboard { rtf: Some(rtf::write(fragment)?), html: Some(html::write_fragment(fragment)?), text: Some(text::to_string(fragment)) })
}

/// Reads the richest form that can be read: RTF, then HTML, then text. A damaged form falls back on the next.
pub fn paste(content: &Clipboard) -> Result<Document> {
    let rich = content.rtf.as_deref().map(rtf::read).and_then(Result::ok);
    if let Some(doc) = rich.or_else(|| content.html.as_deref().map(html::read_fragment).and_then(Result::ok)) {
        return Ok(doc);
    }
    text::from_str(content.text.as_deref().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::panic)]
    use super::*;

    #[test]
    fn the_richest_readable_form_wins() {
        let Ok(doc) = html::read_fragment("<p><b>gras</b></p>") else { panic!("unread") };
        let Ok(mut content) = copy(&doc) else { panic!("uncopied") };
        let bold = |c: &Clipboard| paste(c).ok().and_then(|d| d.sections[0].blocks[0].as_paragraph().map(|p| p.runs[0].props.bold));
        assert_eq!(bold(&content), Some(Some(true)));
        content.rtf = Some(b"broken".to_vec());
        assert_eq!(bold(&content), Some(Some(true)));
        content.html = None;
        assert_eq!(bold(&content), Some(None));
        assert_eq!(paste(&Clipboard::default()).ok().map(|d| d.plain_text()).as_deref(), Some(""));
    }
}
