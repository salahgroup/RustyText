//! Footnotes, endnotes and comments with their replies.

use super::Reader;
use crate::values::{int, on};
use crate::xml::Element;
use rt_core::Result;
use rt_document::{Comment, CommentId, Document, Note, NoteId, NoteKind};
use std::collections::HashMap;
use std::sync::Arc;

const MAX_NOTES: usize = 20_000;

/// The real notes of a part, separators left out.
fn entries<'a>(root: &'a Element, name: &'a str) -> impl Iterator<Item = (i64, &'a Element)> {
    root.elements()
        .filter(move |e| e.name == name && e.attr("w:type").is_none_or(|t| t == "normal"))
        .filter_map(|e| Some((e.attr("w:id").and_then(int)?, e)))
        .take(MAX_NOTES)
}

fn notes(r: &mut Reader, document: &mut Document, kind: NoteKind) -> Result<()> {
    let (part, element) = match kind {
        NoteKind::Footnote => ("footnotes", "w:footnote"),
        NoteKind::Endnote => ("endnotes", "w:endnote"),
    };
    let Some((name, root)) = r.related(part)? else { return Ok(()) };
    let base = document.notes.len() as u32;
    let found: Vec<(i64, &Element)> = entries(&root, element).collect();
    // Identifiers first: a note may mention another one.
    for (n, (file_id, _)) in (1u32..).zip(&found) {
        r.notes.insert((kind == NoteKind::Endnote, *file_id), NoteId(base + n));
    }
    for (file_id, e) in found {
        let Some(id) = r.notes.get(&(kind == NoteKind::Endnote, file_id)).copied() else { continue };
        let blocks = r.inside(Some(&name), e, |r| r.container(e))?;
        document.notes.insert(id, Arc::new(Note { kind, custom: None, blocks }));
    }
    Ok(())
}

/// The `w14:paraId` of the last paragraph, which `commentsExtended` speaks of.
fn last_paragraph_id(e: &Element) -> Option<&str> {
    e.elements().filter(|p| p.name == "w:p").last()?.attr("w14:paraId")
}

fn threads(r: &mut Reader, document: &mut Document, paragraphs: &HashMap<String, CommentId>) -> Result<()> {
    let Some((_, root)) = r.related("commentsExtended")? else { return Ok(()) };
    for e in root.elements().filter(|e| e.name == "w15:commentEx") {
        let Some(id) = e.attr("w15:paraId").and_then(|p| paragraphs.get(p)).copied() else { continue };
        let parent = e.attr("w15:paraIdParent").and_then(|p| paragraphs.get(p)).copied().filter(|p| *p != id);
        if let Some(comment) = document.comments.get_mut(&id) {
            let comment = Arc::make_mut(comment);
            comment.parent = parent;
            comment.resolved = e.attr("w15:done").is_some_and(|v| on(Some(v)));
        }
    }
    Ok(())
}

fn comments(r: &mut Reader, document: &mut Document) -> Result<()> {
    let Some((name, root)) = r.related("comments")? else { return Ok(()) };
    let found: Vec<(i64, &Element)> = entries(&root, "w:comment").collect();
    for (n, (file_id, _)) in (0u32..).zip(&found) {
        r.comments.insert(*file_id, CommentId(n));
    }
    let mut paragraphs = HashMap::new();
    for (file_id, e) in found {
        let Some(id) = r.comments.get(&file_id).copied() else { continue };
        paragraphs.extend(last_paragraph_id(e).map(|p| (p.to_owned(), id)));
        let blocks = r.inside(Some(&name), e, |r| r.container(e))?;
        let text = |k| e.attr(k).unwrap_or_default().to_owned();
        let comment =
            Comment { author: text("w:author"), initials: text("w:initials"), date: text("w:date"), blocks, parent: None, resolved: false };
        document.comments.insert(id, Arc::new(comment));
    }
    threads(r, document, &paragraphs)
}

pub(super) fn read(r: &mut Reader, document: &mut Document) -> Result<()> {
    comments(r, document)?;
    notes(r, document, NoteKind::Footnote)?;
    notes(r, document, NoteKind::Endnote)?;
    Ok(())
}

impl Reader<'_> {
    /// Records the sign written after a note reference.
    pub(super) fn set_note_sign(&mut self, note: NoteId, sign: String) {
        if !sign.is_empty() {
            self.note_signs.push((note, sign));
        }
    }
}

/// Applies the signs gathered while reading the text.
pub(super) fn apply_signs(document: &mut Document, signs: Vec<(NoteId, String)>) {
    for (id, sign) in signs {
        if let Some(note) = document.notes.get_mut(&id) {
            Arc::make_mut(note).custom = Some(sign);
        }
    }
}
