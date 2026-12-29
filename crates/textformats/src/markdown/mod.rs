//! CommonMark with tables, footnotes, task lists and strikethrough.

mod read;
#[cfg(test)]
mod tests;
mod write;

pub use read::{from_str, read};
pub use write::{to_string, write};

use pulldown_cmark::Options;

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}
