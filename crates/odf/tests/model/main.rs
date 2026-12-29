//! A document built in memory, using what the model can hold, must come back as it was.

#[path = "../common/mod.rs"]
mod common;
mod content;
mod layout;

use common::{difference, portrait};
use rt_document::Document;

fn comes_back(doc: &Document) {
    for (name, write) in [("odt", rt_odf::write as fn(&Document) -> _), ("fodt", rt_odf::write_flat)] {
        let back = write(doc).and_then(|bytes| rt_odf::read(&bytes));
        match back {
            Ok(mut back) => {
                // `rt:` entries are what the reader infers for the layout, not part of the file.
                back.meta.custom.retain(|key, _| !key.starts_with("rt:") || doc.meta.custom.contains_key(key));
                if let Some(d) = difference(&portrait(doc), &portrait(&back)) {
                    panic_with(name, &d)
                }
            }
            Err(e) => panic_with(name, &e.to_string()),
        }
    }
}

#[allow(clippy::panic)]
fn panic_with(name: &str, what: &str) {
    panic!("{name}: {what}")
}

/// Reading what was written for `doc` once gives what the file form can hold; the rest must be stable.
fn normalised(doc: &Document) -> Document {
    rt_odf::write(doc).and_then(|bytes| rt_odf::read(&bytes)).unwrap_or_default()
}
