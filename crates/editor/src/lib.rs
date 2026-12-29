//! Editing: commands on a document and its selection, with undo. Knows nothing of the screen.

mod access;
mod case;
mod check;
mod clipboard;
mod command;
mod delete;
mod find;
mod format;
mod history;
mod lists;
mod nav;
mod notes;
mod objects;
mod para;
mod revisions;
mod select;
mod settings;
mod state;
mod table;
mod table_cells;
mod text;
mod toc;

pub use check::check;
pub use command::{Case, Command, FormatClip, ListKind};
pub use find::Query;
pub use nav::Motion;
pub use state::State;

use history::{Change, Entry, Tx};
use rt_document::{CharProps, Document, Position, Range, Story};

/// A document being edited.
pub struct Editor {
    pub document: Document,
    pub selection: Range,
    /// Name put on comments and tracked changes.
    pub author: String,
    /// RFC 3339 time put on comments and tracked changes; the editor has no clock.
    pub date: String,
    /// Format chosen with a bare caret, for the next characters typed there.
    pending: Option<(Position, CharProps)>,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    undo_limit: usize,
}

/// A command being run.
pub(crate) struct Op<'a> {
    pub tx: Tx<'a>,
    pub sel: Range,
    pub pending: Option<(Position, CharProps)>,
    pub author: &'a str,
    pub date: &'a str,
}

impl Editor {
    pub fn new(document: Document) -> Self {
        let mut editor = Self {
            document,
            selection: Range::caret(Position::body(0, 0)),
            author: String::new(),
            date: String::new(),
            pending: None,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_limit: 10_000,
        };
        editor.selection = Range::caret(nav::sanitize(&editor.document, &editor.selection.head));
        editor
    }

    /// Sets how many steps can be undone.
    pub fn set_undo_limit(&mut self, limit: usize) {
        self.undo_limit = limit;
    }

    /// Runs a command; returns whether anything changed.
    pub fn run(&mut self, command: Command) -> bool {
        self.sanitize();
        let before = self.selection.clone();
        let group = self.typing_group(&command);
        let typing = command.is_typing();
        let pending = self.pending.take();
        let mut op = Op {
            tx: Tx::new(&mut self.document),
            sel: before.clone(),
            pending: pending.filter(|(at, _)| before.is_caret() && *at == before.head),
            author: &self.author,
            date: &self.date,
        };
        op.tx.saved = group;
        let foreign = command.brings_content();
        let chooses = matches!(command, Command::Format(_));
        op.dispatch(command);
        let Op { tx, sel, pending, .. } = op;
        let saved = tx.saved;
        let mut changes = tx.changes;
        // A format chosen for the next characters changes what the toolbar shows.
        let moved = sel != before || (chooses && pending.is_some());
        self.pending = pending;
        self.selection = sel;
        self.sanitize();
        let after = self.selection.clone();
        if group.is_some()
            && changes.is_empty()
            && saved.is_some()
            && let Some(last) = self.undo.last_mut()
        {
            last.after = after;
            self.redo.clear();
            return true;
        }
        if !typing && changes.iter().all(|c| c.is_noop(&self.document)) {
            // Put back the shared blocks, which the layout recognises by pointer.
            history::revert(&mut self.document, changes);
            return moved;
        }
        if changes.is_empty() {
            return moved;
        }
        // Content built elsewhere is refused when it would break the document.
        if foreign && check(&self.document).is_err() {
            let again = history::revert(&mut self.document, changes);
            if check(&self.document).is_ok() {
                self.selection = before;
                return false;
            }
            changes = history::revert(&mut self.document, again);
        }
        let key = match changes.as_slice() {
            [Change::Splice { story, section, at, count: 1, old }] if typing && old.len() == 1 => Some((*story, *section, *at)),
            _ => None,
        };
        changes.shrink_to_fit();
        self.redo.clear();
        self.undo.push(Entry { changes, before, after, typing: key });
        if self.undo.len() > self.undo_limit {
            // Dropped in batches so that a long session does not shift the list at every step.
            let excess = self.undo.len() - self.undo_limit + self.undo_limit / 8;
            self.undo.drain(..excess.min(self.undo.len()));
        }
        true
    }

    /// The block already saved by the typing this command goes on with.
    fn typing_group(&self, command: &Command) -> Option<history::Saved> {
        let Command::Insert(text) = command else { return None };
        let last = self.undo.last()?;
        if !command.is_typing() || last.after != self.selection || !self.selection.is_caret() {
            return None;
        }
        // A new word starts a new step.
        let head = &self.selection.head;
        let after_space = access::paragraph(&self.document, head)
            .and_then(|p| p.text.get(..head.offset))
            .is_some_and(|t| t.ends_with(char::is_whitespace));
        if after_space && !text.starts_with(char::is_whitespace) { None } else { last.typing }
    }

    pub fn undo(&mut self) -> bool {
        let Some(entry) = self.undo.pop() else { return false };
        let changes = history::revert(&mut self.document, entry.changes);
        self.selection = entry.before.clone();
        self.pending = None;
        self.redo.push(Entry { changes, typing: None, ..entry });
        self.sanitize();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(entry) = self.redo.pop() else { return false };
        let changes = history::revert(&mut self.document, entry.changes);
        self.selection = entry.after.clone();
        self.pending = None;
        self.undo.push(Entry { changes, typing: None, ..entry });
        self.sanitize();
        true
    }

    /// Brings both ends of the selection back into the document.
    fn sanitize(&mut self) {
        let anchor = nav::sanitize(&self.document, &self.selection.anchor);
        let head = nav::sanitize(&self.document, &self.selection.head);
        // A selection cannot go from one story to another.
        let anchor = if anchor.story == head.story { anchor } else { head.clone() };
        self.selection = Range { anchor, head };
    }

    /// Story the caret is in.
    pub fn story(&self) -> Story {
        self.selection.head.story
    }
}
