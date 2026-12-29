//! Rich Text Format 1.9: the clipboard format between applications.

mod codepage;
mod header;
mod lexer;
mod objects;
mod props;
mod read;
mod styles;
mod tables;
#[cfg(test)]
pub(crate) mod tests;
mod write;

pub use read::read;
pub use write::write;

/// Deepest nesting of groups.
const MAX_GROUPS: usize = 1_000;
