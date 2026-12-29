//! Corrections made while typing, each one a step that Ctrl+Z takes back.

use crate::session::Session;
use rt_document::{Position, Range};
use rt_editor::{Command, ListKind};
use rt_language::{Action, AutoCorrect};

pub fn apply(session: &mut Session) {
    let head = session.range().head.clone();
    let doc = session.doc();
    let Some(p) = doc.paragraph(&head) else { return };
    let language = session.editor().state().char.language.unwrap_or_else(|| doc.settings.language.clone());
    let Some(found) = AutoCorrect::new(&language).and_then(|a| a.in_paragraph(p, head.offset)) else { return };
    let at = |offset| Position { offset, ..head.clone() };
    let range = Range { anchor: at(found.range.start), head: at(found.range.end) };
    let after = head.offset.saturating_sub(found.range.len()) + found.replacement.len();
    let depth = session.editor().undo_depth();
    match found.action {
        Action::Text => {
            session.select(range);
            session.run(Command::Insert(found.replacement));
            // The correction may sit before the character just typed.
            session.caret_at(at(after));
        }
        Action::Bullets | Action::Numbering => {
            let kind = if found.action == Action::Bullets { ListKind::Bullets } else { ListKind::Numbers };
            session.select(range);
            session.run(Command::Delete);
            session.run(Command::ToggleList(kind));
        }
        Action::Link(url) => {
            session.select(range);
            session.run(Command::InsertLink { url, title: String::new(), text: String::new() });
            session.caret_at(head);
        }
    }
    session.join(depth);
}
