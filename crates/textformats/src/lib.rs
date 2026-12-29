//! Plain text, HTML, Markdown and RTF: files and clipboard.

mod build;
pub mod clipboard;
pub mod html;
pub mod markdown;
pub mod rtf;
pub mod text;
mod walk;

pub use build::MAX_INPUT;
