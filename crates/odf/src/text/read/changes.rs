//! Tracked changes. Deleted text is stored apart in the file; the model keeps it in place, marked.

use super::Reader;
use super::paragraph::Builder;
use crate::common::chars::clip;
use crate::common::xml::Element;
use crate::text::edit::append;
use rt_core::{Error, Result};
use rt_document::{Block, CharProps, Mark, MarkKind, Paragraph, Revision, RevisionKind};
use std::sync::Arc;

const MAX_CHANGES: usize = 20_000;

pub(super) struct Change {
    revision: Revision,
    /// The removed paragraphs of a deletion.
    content: Vec<Arc<Block>>,
}

impl Reader<'_> {
    pub(super) fn collect_changes(&mut self, body: &Element) -> Result<()> {
        let regions = body.child("text:tracked-changes").into_iter().flat_map(Element::elements);
        for region in regions.filter(|r| r.name == "text:changed-region") {
            if self.changes.len() >= MAX_CHANGES {
                return Err(Error::TooLarge("too many tracked changes".into()));
            }
            let id = region.attr("text:id").or_else(|| region.attr("xml:id"));
            let (Some(id), Some(change)) = (id, region.elements().next()) else { continue };
            let info = change.child("office:change-info");
            let text_of = |name: &str| clip(&info.and_then(|i| i.child(name)).map(Element::text).unwrap_or_default());
            let kind = match change.name.as_str() {
                "text:insertion" => RevisionKind::Insertion,
                "text:deletion" => RevisionKind::Deletion,
                "text:format-change" => {
                    let old = change.attr("rt:old-style");
                    let old: CharProps = old.map(|n| self.text_ref(n, rt_core::Length::pt(12.0)).1).unwrap_or_default();
                    RevisionKind::Format(Box::new(old), None)
                }
                _ => continue,
            };
            let content = if kind == RevisionKind::Deletion {
                self.story(change.elements().filter(|c| c.name != "office:change-info"))?
            } else {
                Vec::new()
            };
            let revision = Revision { kind, author: text_of("dc:creator"), date: text_of("dc:date") };
            self.changes.insert(id.to_owned(), Change { revision, content });
        }
        Ok(())
    }

    pub(super) fn change_mark(&self, id: &str) -> Option<MarkKind> {
        self.changes.get(id).map(|c| MarkKind::Revision(c.revision.clone()))
    }

    /// Puts the removed text back where it was, marked as deleted. Each change is used once.
    pub(super) fn deletion(&mut self, id: &str, out: &mut Builder) -> Result<()> {
        let Some(change) = self.changes.remove(id) else { return Ok(()) };
        let kind = MarkKind::Revision(change.revision);
        let count = change.content.len();
        for (i, block) in change.content.into_iter().enumerate() {
            let Block::Paragraph(mut removed) = Arc::unwrap_or_clone(block) else { continue };
            if i == 1 {
                // The paragraph holding the point is complete with the first removed one.
                self.finish(out)?;
            }
            if i > 0 && i + 1 < count {
                mark_all(&mut removed, &kind);
                out.done.push(removed);
                continue;
            }
            if i > 0 {
                // What follows belongs to the last removed paragraph, which keeps its own format.
                out.current =
                    Paragraph { style: removed.style.clone(), props: removed.props.clone(), list: removed.list, ..Paragraph::default() };
                out.current.mark = removed.mark.clone();
            }
            let start = out.len();
            append(&mut out.current, removed);
            out.current.marks.push(Mark { range: start..out.len(), kind: kind.clone() });
        }
        Ok(())
    }
}

fn mark_all(p: &mut Paragraph, kind: &MarkKind) {
    p.marks.push(Mark { range: 0..p.text.len(), kind: kind.clone() })
}
