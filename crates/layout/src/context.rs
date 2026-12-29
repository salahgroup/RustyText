use crate::text::Shaper;
use crate::{Hyphenator, Options};
use rt_document::Document;
use rt_fonts::FontStore;

/// What measuring a paragraph needs.
pub(crate) struct TextEnv<'a> {
    pub doc: &'a Document,
    pub store: &'a FontStore,
    pub shaper: &'a mut Shaper,
    pub options: &'a Options,
    pub hyphenator: Option<&'a Hyphenator>,
}
