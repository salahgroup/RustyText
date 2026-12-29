//! Footnotes, endnotes and comments.

use super::paragraph::run;
use super::props::val;
use super::{OFFICE, Writer};
use crate::xml::{Element, Node};
use rt_core::Result;
use rt_document::{CommentId, NoteKind, StyleId};

const BASE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.";

/// Puts `run` at the start of the first paragraph, after its properties.
fn prefix_run(blocks: &mut [Element], run: Element) {
    let Some(p) = blocks.iter_mut().find(|b| b.name == "w:p") else { return };
    let at = usize::from(p.child("w:pPr").is_some());
    p.children.insert(at.min(p.children.len()), Node::Element(run));
}

fn separator(tag: &str, kind: &str, id: i32) -> Element {
    let spacing = Element::new("w:spacing").with("w:after", 0).with("w:line", 240).with("w:lineRule", "auto");
    let mark = Element::new(if kind == "separator" { "w:separator" } else { "w:continuationSeparator" });
    let p = Element::new("w:p").child_el(Element::new("w:pPr").child_el(spacing)).child_el(Element::new("w:r").child_el(mark));
    Element::new(tag).with("w:type", kind).with("w:id", id).child_el(p)
}

impl Writer<'_> {
    pub(super) fn notes(&mut self, kind: NoteKind) -> Result<()> {
        let (name, root, tag, reference, style) = match kind {
            NoteKind::Footnote => ("footnotes", "w:footnotes", "w:footnote", "w:footnoteRef", "FootnoteReference"),
            NoteKind::Endnote => ("endnotes", "w:endnotes", "w:endnote", "w:endnoteRef", "EndnoteReference"),
        };
        // Word expects the separators whether or not there is a note.
        let part = format!("word/{name}.xml");
        let document = self.document;
        self.part(&part, &format!("{BASE}{name}+xml"), |w| {
            let mut e = Element::new(root).child_el(separator(tag, "separator", -1)).child_el(separator(tag, "continuationSeparator", 0));
            for (id, note) in document.notes.iter().filter(|(_, n)| n.kind == kind) {
                let Some((_, number)) = w.note_ids.get(id).copied() else { continue };
                let mut blocks = w.blocks(&note.blocks, None)?;
                if note.custom.is_none() {
                    let mut rpr = Element::new("w:rPr");
                    if document.styles.styles.contains_key(&StyleId(style.into())) {
                        rpr.push(val("w:rStyle", style));
                    } else {
                        rpr.push(val("w:vertAlign", "superscript"));
                    }
                    prefix_run(&mut blocks, run(&rpr, [Element::new(reference)]));
                }
                let mut entry = Element::new(tag).with("w:id", number);
                if blocks.is_empty() {
                    entry.push(Element::new("w:p"));
                }
                blocks.into_iter().for_each(|b| entry.push(b));
                e.push(entry);
            }
            Ok(e)
        })?;
        self.relate(&format!("{OFFICE}{name}"), &part, false);
        Ok(())
    }

    /// Replies that have no range of their own in the text.
    pub(super) fn replies(&self, id: CommentId) -> Vec<CommentId> {
        self.reply_map.get(&id).cloned().unwrap_or_default()
    }

    pub(super) fn comments(&mut self) -> Result<()> {
        let document = self.document;
        if document.comments.is_empty() {
            return Ok(());
        }
        let paragraph_id = |id: CommentId| format!("{:08X}", 0x1000_0000u32.wrapping_add(id.0 % 0x6000_0000));
        let part = "word/comments.xml";
        self.part(part, &format!("{BASE}comments+xml"), |w| {
            let mut root = Element::new("w:comments").with("mc:Ignorable", "w14");
            for (id, comment) in &document.comments {
                let mut blocks = w.blocks(&comment.blocks, None)?;
                if let Some(last) = blocks.iter_mut().rev().find(|b| b.name == "w:p") {
                    last.attrs.push(("w14:paraId".into(), paragraph_id(*id)));
                }
                prefix_run(&mut blocks, run(&Element::new("w:rPr"), [Element::new("w:annotationRef")]));
                let mut e = Element::new("w:comment").with("w:id", id.0).with("w:author", &comment.author);
                if !comment.date.is_empty() {
                    e = e.with("w:date", &comment.date);
                }
                e = e.with("w:initials", &comment.initials);
                blocks.into_iter().for_each(|b| e.push(b));
                root.push(e);
            }
            Ok(root)
        })?;
        self.relate(&format!("{OFFICE}comments"), part, false);
        let extended = "word/commentsExtended.xml";
        self.part(extended, &format!("{BASE}commentsExtended+xml"), |_| {
            let mut root = Element::new("w15:commentsEx").with("mc:Ignorable", "w15");
            for (id, comment) in &document.comments {
                let mut e = Element::new("w15:commentEx").with("w15:paraId", paragraph_id(*id));
                if let Some(parent) = comment.parent.filter(|p| document.comments.contains_key(p)) {
                    e = e.with("w15:paraIdParent", paragraph_id(parent));
                }
                root.push(e.with("w15:done", u8::from(comment.resolved)));
            }
            Ok(root)
        })?;
        self.relate("http://schemas.microsoft.com/office/2011/relationships/commentsExtended", extended, false);
        Ok(())
    }
}
