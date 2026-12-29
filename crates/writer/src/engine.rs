//! The fonts and the layout engine set up the one way the screen and the PDF export share.

use rt_core::Result;
use rt_document::Document;
use rt_fonts::FontStore;
use rt_layout::Engine;
use std::sync::{Arc, LazyLock};

/// Fonts of the system are found once: scanning them takes time.
pub fn fonts() -> FontStore {
    static STORE: LazyLock<FontStore> =
        LazyLock::new(|| if cfg!(target_arch = "wasm32") { FontStore::bundled() } else { FontStore::with_system() });
    STORE.clone()
}

pub fn engine() -> Engine {
    let mut engine = Engine::new(fonts());
    engine.set_hyphenator(Some(Arc::new(rt_language::hyphenate)));
    engine
}

pub fn export_pdf(document: &Document, archive: bool, bookmarks: bool) -> Result<Vec<u8>> {
    let mut engine = engine();
    engine.options.printing = true;
    let layout = engine.layout(document);
    let bookmarks = if bookmarks { layout.outline().to_vec() } else { Vec::new() };
    let options = rt_pdf::PdfOptions { archive, bookmarks };
    rt_pdf::write(&layout.pages, &document.media, &engine.fonts, &document.meta, &options)
}
