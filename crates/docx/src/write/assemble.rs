//! Nests the flat sequence of runs inside hyperlinks, tracked changes and content controls.

use super::Writer;
use crate::xml::Element;
use rt_core::Result;
use rt_document::{MarkKind, Revision, RevisionKind};

pub(super) enum Item {
    /// The link and revisions of the runs that follow.
    Context {
        link: Option<MarkKind>,
        revisions: Vec<Revision>,
    },
    Run(Element),
    /// A range boundary, which needs no wrapper.
    Between(Element),
    /// `w:sdt` with its properties, without content.
    OpenControl(Element),
    CloseControl,
}

/// Word refuses a file whose link targets hold characters no address may have.
fn uri(address: &str) -> String {
    let mut out = String::with_capacity(address.len());
    for c in address.chars() {
        match c {
            ' ' | '"' | '<' | '>' | '\0'..='\u{1F}' => out.push_str(&format!("%{:02X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out
}

#[derive(Default)]
struct Level {
    done: Vec<Element>,
    /// The link being filled.
    link: Option<(MarkKind, Vec<Element>)>,
    /// The tracked change being filled, inside the link if any.
    revised: Option<(Vec<Revision>, Vec<Element>)>,
    /// Properties of the content control this level fills.
    control: Option<Element>,
}

impl Level {
    fn target(&mut self) -> &mut Vec<Element> {
        match &mut self.link {
            Some((_, inner)) => inner,
            None => &mut self.done,
        }
    }

    fn close_revision(&mut self, writer: &mut Writer) {
        let Some((revisions, mut inner)) = self.revised.take() else { return };
        for revision in revisions.iter().rev() {
            let tag = if matches!(revision.kind, RevisionKind::Deletion) { "w:del" } else { "w:ins" };
            let mut e = writer.revision_element(tag, &revision.author, &revision.date);
            inner.drain(..).for_each(|c| e.push(c));
            inner.push(e);
        }
        self.target().extend(inner);
    }

    fn close_link(&mut self, writer: &mut Writer, link_type: &str) {
        self.close_revision(writer);
        let Some((MarkKind::Link { url, title }, inner)) = self.link.take() else { return };
        let mut e = Element::new("w:hyperlink");
        let (address, anchor) = url.split_once('#').map_or((url.as_str(), None), |(a, b)| (a, Some(b)));
        if !address.is_empty() {
            e = e.with("r:id", writer.relate(link_type, &uri(address), true));
        }
        if let Some(anchor) = anchor {
            e = e.with("w:anchor", anchor);
        }
        if !title.is_empty() {
            e = e.with("w:tooltip", title);
        }
        inner.into_iter().for_each(|c| e.push(c));
        self.done.push(e);
    }

    /// The finished content control around what this level holds.
    fn finish(mut self, writer: &mut Writer, link_type: &str) -> (Option<Element>, Vec<Element>) {
        self.close_link(writer, link_type);
        (self.control.take(), self.done)
    }
}

fn close_control(levels: &mut Vec<Level>, writer: &mut Writer, link_type: &str) {
    if levels.len() < 2 {
        return;
    }
    let Some(level) = levels.pop() else { return };
    let (control, content) = level.finish(writer, link_type);
    if let (Some(mut control), Some(parent)) = (control, levels.last_mut()) {
        let mut inner = Element::new("w:sdtContent");
        content.into_iter().for_each(|c| inner.push(c));
        control.push(inner);
        parent.done.push(control);
    }
}

/// The children of a `w:p` after its properties.
pub(super) fn assemble(writer: &mut Writer, items: Vec<Item>, link_type: &str) -> Result<Vec<Element>> {
    let mut levels = vec![Level::default()];
    let mut context: (Option<MarkKind>, Vec<Revision>) = (None, Vec::new());
    for item in items {
        if let Item::Context { link, revisions } = item {
            context = (link, revisions);
            continue;
        }
        if matches!(item, Item::CloseControl) {
            close_control(&mut levels, writer, link_type);
            continue;
        }
        let Some(level) = levels.last_mut() else { break };
        match item {
            Item::Run(element) => {
                if level.link.as_ref().map(|l| &l.0) != context.0.as_ref() {
                    level.close_link(writer, link_type);
                    level.link = context.0.clone().map(|k| (k, Vec::new()));
                }
                if level.revised.as_ref().map(|r| r.0.as_slice()).unwrap_or_default() != context.1.as_slice() {
                    level.close_revision(writer);
                    level.revised = (!context.1.is_empty()).then(|| (context.1.clone(), Vec::new()));
                }
                match &mut level.revised {
                    Some((_, inner)) => inner.push(element),
                    None => level.target().push(element),
                }
            }
            Item::Between(element) => {
                level.close_revision(writer);
                level.target().push(element);
            }
            Item::OpenControl(control) => {
                level.close_link(writer, link_type);
                levels.push(Level { control: Some(control), ..Level::default() });
            }
            Item::Context { .. } | Item::CloseControl => {}
        }
    }
    // A control never closed, after an edit removed its end.
    while levels.len() > 1 {
        close_control(&mut levels, writer, link_type);
    }
    Ok(levels.pop().map(|l| l.finish(writer, link_type).1).unwrap_or_default())
}
