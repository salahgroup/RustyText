//! Units, colours and identifiers shared by every RustyText crate.

mod color;
mod error;
mod geometry;
mod length;

pub use color::Color;
pub use error::{Error, Result};
pub use geometry::{Insets, Point, Rect, Size};
pub use length::Length;

use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

/// Identity of a block, table cell, note or drawing. Unique within the process, never reused.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct NodeId(pub u64);

static NEXT: AtomicU64 = AtomicU64::new(1);

impl NodeId {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "n{}", self.0)
    }
}

/// BCP 47 language tag, such as `fr-FR`.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Language(pub String);

impl Default for Language {
    fn default() -> Self {
        Self("fr-FR".into())
    }
}
