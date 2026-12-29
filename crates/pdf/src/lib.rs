//! Writes laid out pages as a PDF file.
//!
//! Reading of the scene, where `rt-scene` leaves a choice:
//! - glyph positions and advances are final; [`rt_scene::GlyphRun::scale`] only stretches the shapes;
//! - the children of a group are in page coordinates;
//! - the `source` of a picture is the share cut off on each side.

mod draw;
mod fonts;
mod links;
mod media;
mod meta;
mod raster;
mod svg;
mod text;
mod units;

use krilla::configure::{Archival, ConfigurationBuilder};
use krilla::{Document, SerializeSettings};
use rt_core::{Error, Language, Result};
use rt_document::{Media, MediaId, Metadata};
use rt_scene::{FontSource, Page};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct PdfOptions {
    /// PDF/A-2b, for archiving.
    pub archive: bool,
    /// Outline shown beside the pages: level from 1, title, page index.
    pub bookmarks: Vec<(u8, String, usize)>,
}

/// Writes the pages; the language is taken from the `Language` custom property of `meta`, if any.
pub fn write(
    pages: &[Arc<Page>],
    media: &BTreeMap<MediaId, Arc<Media>>,
    fonts: &dyn FontSource,
    meta: &Metadata,
    options: &PdfOptions,
) -> Result<Vec<u8>> {
    let language = meta.custom.get("Language").map(|tag| Language(tag.clone()));
    write_in_language(pages, media, fonts, meta, options, language.as_ref())
}

/// Like [`write`], with the language of the document (`Settings::language`).
pub fn write_in_language(
    pages: &[Arc<Page>],
    media: &BTreeMap<MediaId, Arc<Media>>,
    fonts: &dyn FontSource,
    meta: &Metadata,
    options: &PdfOptions,
    language: Option<&Language>,
) -> Result<Vec<u8>> {
    let mut document = Document::new_with(settings(options.archive)?);
    document.set_metadata(meta::metadata(meta, language));
    let mut ctx = draw::Context::new(media, fonts, options.archive);
    for page in pages {
        ctx.page(&mut document, page, pages.len())?;
    }
    // A file without any page is rejected by most readers.
    if pages.is_empty() {
        document.start_page();
    }
    if let Some(outline) = links::outline(&options.bookmarks, pages.len()) {
        document.set_outline(outline);
    }
    document.finish().map_err(|e| Error::invalid("pdf", e))
}

fn settings(archive: bool) -> Result<SerializeSettings> {
    let mut builder = ConfigurationBuilder::new();
    if archive {
        builder = builder.with_archival_validator(Archival::A2_B);
    }
    let configuration = builder.finish().map_err(|e| Error::Unsupported(format!("PDF/A: {e:?}")))?;
    Ok(SerializeSettings { configuration, enable_tagging: false, ..SerializeSettings::default() })
}
