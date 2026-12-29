use crate::{Comment, CommentId, ListDef, ListId, Note, NoteId, NoteSettings, Paragraph, Section, StyleSheet, Table};
use rt_core::{Language, Length, NodeId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Document {
    pub meta: Metadata,
    pub settings: Settings,
    pub styles: Arc<StyleSheet>,
    pub lists: Arc<BTreeMap<ListId, ListDef>>,
    /// Never empty; the text body is the blocks of every section, in order.
    pub sections: Vec<Section>,
    pub notes: BTreeMap<NoteId, Arc<Note>>,
    pub comments: BTreeMap<CommentId, Arc<Comment>>,
    pub media: BTreeMap<MediaId, Arc<Media>>,
    /// Parts of the file that was read which the model does not describe (macros, theme, charts), by their name in it.
    /// Only the format that filled them writes them back.
    pub parts: BTreeMap<String, Arc<Media>>,
}

/// A paragraph or a table. Every container (section, cell, header, note, text frame) holds at least one block,
/// and its last block is a paragraph so the caret always has a place.
#[allow(clippy::large_enum_variant)] // Blocks are always behind an `Arc`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Block {
    Paragraph(Paragraph),
    Table(Table),
}

impl Block {
    pub fn id(&self) -> NodeId {
        match self {
            Self::Paragraph(p) => p.id,
            Self::Table(t) => t.id,
        }
    }
    pub fn as_paragraph(&self) -> Option<&Paragraph> {
        match self {
            Self::Paragraph(p) => Some(p),
            Self::Table(_) => None,
        }
    }
    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Self::Table(t) => Some(t),
            Self::Paragraph(_) => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct MediaId(pub String);

/// An embedded picture, kept exactly as it was in the file.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Media {
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Metadata {
    pub title: String,
    pub subject: String,
    pub author: String,
    pub last_author: String,
    pub description: String,
    pub keywords: Vec<String>,
    /// RFC 3339, empty when unknown.
    pub created: String,
    pub modified: String,
    pub editing_minutes: u32,
    pub revision: u32,
    pub custom: BTreeMap<String, String>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub default_tab: Length,
    pub language: Language,
    pub hyphenate: bool,
    pub even_odd_headers: bool,
    pub track_changes: bool,
    pub footnotes: NoteSettings,
    pub endnotes: NoteSettings,
    /// Version of Word whose layout rules apply: 15 is the current one, 11 to 14 older ones.
    pub compatibility: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_tab: Length::cm(1.25),
            language: Language::default(),
            hyphenate: false,
            even_odd_headers: false,
            track_changes: false,
            footnotes: NoteSettings::footnotes(),
            endnotes: NoteSettings::endnotes(),
            compatibility: 15,
        }
    }
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// An empty A4 document with the built-in styles and one empty paragraph.
    pub fn new() -> Self {
        Self {
            meta: Metadata::default(),
            settings: Settings::default(),
            styles: Arc::new(StyleSheet::built_in()),
            lists: Arc::default(),
            sections: vec![Section::default()],
            notes: BTreeMap::new(),
            comments: BTreeMap::new(),
            media: BTreeMap::new(),
            parts: BTreeMap::new(),
        }
    }

    /// A document whose paragraphs are the lines of `text`.
    pub fn from_text(text: &str) -> Self {
        let mut doc = Self::new();
        doc.sections[0].blocks = text.split('\n').map(|l| Arc::new(Block::Paragraph(Paragraph::new(l.trim_end_matches('\r'))))).collect();
        doc
    }

    /// Text of the body, one line per paragraph, cells included in reading order.
    pub fn plain_text(&self) -> String {
        fn walk(blocks: &[Arc<Block>], out: &mut Vec<String>) {
            for block in blocks {
                match &**block {
                    Block::Paragraph(p) => out.push(p.plain_text()),
                    Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| walk(&c.blocks, out)),
                }
            }
        }
        let mut lines = Vec::new();
        self.sections.iter().for_each(|s| walk(&s.blocks, &mut lines));
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_goes_in_and_comes_out() {
        assert_eq!(Document::from_text("un\r\ndeux\n").plain_text(), "un\ndeux\n");
        assert_eq!(Document::new().plain_text(), "");
    }

    #[test]
    fn a_clone_shares_its_blocks() {
        let a = Document::from_text("un\ndeux");
        let mut b = a.clone();
        if let Block::Paragraph(p) = Arc::make_mut(&mut b.sections[0].blocks[0]) {
            p.text.push('!')
        }
        assert!(!Arc::ptr_eq(&a.sections[0].blocks[0], &b.sections[0].blocks[0]));
        assert!(Arc::ptr_eq(&a.sections[0].blocks[1], &b.sections[0].blocks[1]));
        assert_eq!(a.plain_text(), "un\ndeux");
    }
}
