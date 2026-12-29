//! Faces installed on the machine; only their description is read until one is used.

use crate::{Entry, MAX_FONT_BYTES, Source};
use std::path::Path;
use std::sync::{Arc, OnceLock};

pub(crate) fn entries() -> Vec<Entry> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut out: Vec<Entry> = db
        .faces()
        .filter_map(|face| {
            let fontdb::Source::File(path) = &face.source else { return None };
            Some(Entry {
                family: face.families.first()?.0.clone(),
                bold: face.weight.0 >= 600,
                italic: face.style != fontdb::Style::Normal,
                weights: None,
                index: face.index,
                source: Source::File(path.clone()),
                loaded: OnceLock::new(),
            })
        })
        .collect();
    // The order of a directory scan differs between machines; fallback must not.
    out.sort_by(|a, b| (&a.family, a.bold, a.italic, a.index).cmp(&(&b.family, b.bold, b.italic, b.index)));
    out
}

pub(crate) fn read(path: &Path) -> Option<Arc<Vec<u8>>> {
    let size = std::fs::metadata(path).ok().filter(|m| m.is_file())?.len();
    if size > MAX_FONT_BYTES as u64 {
        return None;
    }
    std::fs::read(path).ok().map(Arc::new)
}
