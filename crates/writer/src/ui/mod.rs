//! The bars and the panel around the document.

mod comments;
pub use comments::Reply;
mod current;
pub mod header;
pub mod menus;
pub mod ruler;
pub mod sidebar;
pub mod statusbar;
pub mod toolbar;

pub use current::Current;
