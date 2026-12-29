//! The open document: what is edited, where it came from and whether it is saved.

use crate::{prefs, text};
use rt_document::{Document, Position, Range};
use rt_editor::{Command, Editor, Motion};
use rt_files::Format;
use std::path::PathBuf;

pub struct Session {
    editor: Editor,
    /// Grows at every change of the document.
    pub version: u64,
    saved: u64,
    pub path: Option<PathBuf>,
    pub name: String,
    pub format: Format,
}

impl Session {
    pub fn new(document: Document, name: String) -> Self {
        let mut editor = Editor::new(document);
        let author = std::env::var("USER").unwrap_or_default();
        editor.author = if editor.document.meta.author.is_empty() { author } else { editor.document.meta.author.clone() };
        Self { editor, version: 1, saved: 1, path: None, name, format: Format::Docx }
    }

    pub fn doc(&self) -> &Document {
        &self.editor.document
    }

    pub fn range(&self) -> &Range {
        &self.editor.selection
    }

    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    pub fn dirty(&self) -> bool {
        self.version != self.saved
    }

    pub fn mark_saved(&mut self, version: u64) {
        self.saved = version;
    }

    /// For a recovered document: it differs from anything on disk.
    pub fn mark_unsaved(&mut self) {
        self.saved = 0;
    }

    pub fn select(&mut self, range: Range) {
        self.editor.select(range);
    }

    pub fn caret_at(&mut self, at: Position) {
        self.editor.select(Range::caret(at));
    }

    pub fn move_to(&mut self, to: Motion, extend: bool) {
        self.editor.move_to(to, extend);
    }

    pub fn select_word(&mut self, at: &Position) {
        self.editor.select_word(at);
    }

    pub fn select_paragraph(&mut self, at: &Position) {
        self.editor.select_paragraph(at);
    }

    pub fn select_all(&mut self) {
        self.editor.select_all();
    }

    pub fn run(&mut self, command: Command) -> bool {
        // A format chosen for the next characters changes the toolbar, not the document.
        let chooses = matches!(command, Command::Format(_)) && self.editor.selection.is_caret();
        self.editor.date = prefs::timestamp(prefs::now());
        let changed = self.editor.run(command);
        self.version += u64::from(changed && !chooses);
        changed
    }

    pub fn undo(&mut self) -> bool {
        let changed = self.editor.undo();
        self.version += u64::from(changed);
        changed
    }

    pub fn redo(&mut self) -> bool {
        let changed = self.editor.redo();
        self.version += u64::from(changed);
        changed
    }

    /// Runs several commands as one undo step.
    pub fn grouped(&mut self, commands: impl IntoIterator<Item = Command>) -> bool {
        let depth = self.editor.undo_depth();
        let mut changed = false;
        for command in commands {
            changed |= self.run(command);
        }
        self.editor.join_undo(depth);
        changed
    }

    pub fn selected_text(&self) -> String {
        text::fragment_text(self.editor.copy())
    }
}

impl Session {
    /// Makes one undo step of those made since `depth`.
    pub fn join(&mut self, depth: usize) {
        self.editor.join_undo(depth);
    }
}
