use crate::{Block, NumberFormat};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct NoteId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct CommentId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum NoteKind {
    Footnote,
    Endnote,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Note {
    pub kind: NoteKind,
    /** Fixed sign instead of a number. */
    pub custom: Option<String>,
    pub blocks: Vec<Arc<Block>>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Comment {
    pub author: String,
    pub initials: String,
    pub date: String,
    pub blocks: Vec<Arc<Block>>,
    pub parent: Option<CommentId>,
    pub resolved: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Restart {
    Never,
    EachPage,
    EachSection,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct NoteSettings {
    pub format: NumberFormat,
    pub start: u32,
    pub restart: Restart,
}

impl NoteSettings {
    pub fn footnotes() -> Self {
        Self { format: NumberFormat::Decimal, start: 1, restart: Restart::Never }
    }
    pub fn endnotes() -> Self {
        Self { format: NumberFormat::LowerRoman, start: 1, restart: Restart::Never }
    }
}

/// A tracked change on a stretch of text.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Revision {
    pub kind: RevisionKind,
    pub author: String,
    pub date: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum RevisionKind {
    Insertion,
    Deletion,
    /** Holds the formatting and the character style before the change. */
    Format(Box<crate::CharProps>, Option<crate::StyleId>),
}
