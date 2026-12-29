//! Pictures, frames, links, bookmarks, headers and footers.

use crate::Op;
use crate::access::{self, MAX_DEPTH};
use crate::delete::Refs;
use crate::para;
use rt_core::{Length, NodeId, Size};
use rt_document::{
    Anchor, Block, Crop, Drawing, DrawingKind, HeaderVariant, Inline, MarkKind, Media, MediaId, Paragraph, Position, Range, Story, StyleId,
};
use std::sync::Arc;

/// Largest picture accepted, in bytes.
const MAX_MEDIA: usize = 64 << 20;

fn extension(mime: &str) -> &str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/tiff" => "tif",
        _ => "bin",
    }
}

/// Puts `new` where the drawing with its id is, at this level or inside a group.
fn replace_drawing(d: &mut Drawing, new: &Drawing, depth: usize) {
    if d.id == new.id {
        *d = new.clone();
    } else if let DrawingKind::Group(children) = &mut d.kind
        && depth < MAX_DEPTH
    {
        children.iter_mut().for_each(|(_, c)| replace_drawing(c, new, depth + 1));
    }
}

fn is_link(kind: &MarkKind) -> bool {
    matches!(kind, MarkKind::Link { .. })
}

fn is_named(kind: &MarkKind, wanted: &str) -> bool {
    matches!(kind, MarkKind::Bookmark { name } if name == wanted)
}

impl Op<'_> {
    pub(crate) fn insert_drawing(&mut self, mut drawing: Drawing) {
        self.renew_drawing(&mut drawing);
        self.insert_break(Inline::Drawing(Box::new(drawing)));
    }

    pub(crate) fn insert_image(&mut self, media: Media, width: Length, height: Length) {
        if media.bytes.is_empty() || media.bytes.len() > MAX_MEDIA {
            return;
        }
        let existing = self.tx.doc.media.iter().find(|(_, m)| ***m == media).map(|(id, _)| id.clone());
        let id = existing.unwrap_or_else(|| {
            let ext = extension(&media.mime);
            let id = (1..)
                .map(|n| MediaId(format!("image{n}.{ext}")))
                .find(|id| !self.tx.doc.media.contains_key(id))
                .unwrap_or(MediaId(String::new()));
            self.tx.media(id.clone(), Arc::new(media));
            id
        });
        let side = |v: Length| Length(v.0.clamp(Length::mm(0.5).0, Length::cm(500.0).0));
        self.insert_break(Inline::Drawing(Box::new(Drawing {
            id: NodeId::new(),
            kind: DrawingKind::Image { media: id, crop: Crop::default(), opacity: 1.0 },
            size: Size::new(side(width), side(height)),
            anchor: Anchor::Inline,
            rotation: 0.0,
            flip_horizontal: false,
            flip_vertical: false,
            border: None,
            name: String::new(),
            description: String::new(),
        })));
    }

    pub(crate) fn change_drawing(&mut self, new: Drawing) {
        let Some((host, index)) = access::find_drawing(self.tx.doc, new.id) else { return };
        let before = access::paragraph(self.tx.doc, &host).map(|p| {
            let mut refs = Refs::default();
            refs.add_paragraph(p, 0);
            refs
        });
        let Some(p) = self.tx.para_mut(&host) else { return };
        if let Some(Inline::Drawing(d)) = p.inlines.get_mut(index) {
            replace_drawing(d, &new, 0);
        }
        let mut after = Refs::default();
        after.add_paragraph(p, 0);
        if let Some(before) = before {
            self.drop_orphans(&before, &after);
        }
    }

    pub(crate) fn delete_drawing(&mut self, id: NodeId) {
        let Some((host, index)) = access::find_drawing(self.tx.doc, id) else { return };
        let Some(p) = access::paragraph(self.tx.doc, &host) else { return };
        let Some((offset, _)) = p.text.match_indices(rt_document::OBJECT).nth(index) else { return };
        let mut before = Refs::default();
        before.add_paragraph(p, 0);
        let Some(p) = self.tx.para_mut(&host) else { return };
        para::delete(p, offset..offset + rt_document::OBJECT.len_utf8());
        let mut after = Refs::default();
        after.add_paragraph(p, 0);
        self.sel = Range::caret(Position { offset, ..host });
        self.drop_orphans(&before, &after);
    }

    pub(crate) fn insert_link(&mut self, url: String, title: String, text: &str) {
        if url.is_empty() {
            return;
        }
        if self.sel.is_caret() {
            let shown: String = if text.is_empty() { &url } else { text }.chars().filter(|c| !c.is_control()).collect();
            let start = self.sel.head.offset;
            self.put_text(&shown);
            self.sel.anchor.offset = start;
        }
        let style = StyleId::from("Hyperlink");
        let styled = self.tx.doc.styles.styles.contains_key(&style);
        self.each_paragraph(&mut |p, range| {
            if range.is_empty() {
                return;
            }
            para::remove_marks(p, range.clone(), &is_link);
            para::add_mark(p, range.clone(), MarkKind::Link { url: url.clone(), title: title.clone() });
            if styled {
                para::format_range(p, range, &mut |run| run.style = Some(style.clone()));
            }
        });
        self.sel = Range::caret(self.sel.ordered().1.clone());
    }

    /// Removes the links under the selection, or the one around the caret.
    pub(crate) fn remove_link(&mut self) {
        self.each_paragraph(&mut |p, range| {
            let touched: Vec<_> = p
                .marks
                .iter()
                .filter(|m| is_link(&m.kind) && m.range.start <= range.end && m.range.end >= range.start)
                .map(|m| m.range.clone())
                .collect();
            for r in touched {
                para::remove_marks(p, r.clone(), &is_link);
                para::format_range(p, r, &mut |run| {
                    if run.style.as_ref().is_some_and(|s| s.0 == "Hyperlink") {
                        run.style = None;
                    }
                });
            }
        });
    }

    /// Bookmarks the selection; a name already used moves to the new place.
    pub(crate) fn insert_bookmark(&mut self, name: &str) {
        if name.is_empty() || name.chars().any(char::is_control) {
            return;
        }
        let selected = self.selected();
        self.delete_bookmark(name);
        for (at, range) in selected {
            if let Some(p) = self.tx.para_mut(&at) {
                para::add_mark(p, range, MarkKind::Bookmark { name: name.to_owned() });
            }
        }
    }

    pub(crate) fn delete_bookmark(&mut self, name: &str) {
        let holders: Vec<Position> = access::all_paragraphs(self.tx.doc)
            .into_iter()
            .filter(|(_, p)| p.marks.iter().any(|m| is_named(&m.kind, name)))
            .map(|(at, _)| at)
            .collect();
        for at in holders {
            if let Some(p) = self.tx.para_mut(&at) {
                p.marks.retain(|m| !is_named(&m.kind, name));
            }
        }
    }

    pub(crate) fn edit_header(&mut self, section: usize, footer: bool, variant: HeaderVariant) {
        let Some(current) = self.tx.doc.sections.get(section) else { return };
        let pick = |s: &rt_document::Section| {
            let h = if footer { &s.page.footer } else { &s.page.header };
            h.get(variant).filter(|l| !l.is_empty()).cloned()
        };
        let exists = pick(current).is_some();
        let needs_first = variant == HeaderVariant::First && !current.page.first_page_differs;
        if variant == HeaderVariant::Even && !self.tx.doc.settings.even_odd_headers {
            let mut settings = self.tx.doc.settings.clone();
            settings.even_odd_headers = true;
            self.tx.settings(settings);
        }
        if !exists || needs_first {
            // Start from what the section showed so far, inherited from an earlier one.
            let inherited = self.tx.doc.sections[..section].iter().rev().find_map(pick);
            let mut blocks = pick(&self.tx.doc.sections[section]).or(inherited).unwrap_or_default();
            if !exists {
                self.renew_blocks(&mut blocks);
            }
            if blocks.is_empty() {
                let style = if footer { "Footer" } else { "Header" };
                let known = self.tx.doc.styles.styles.contains_key(&style.into());
                let p = if known { Paragraph::styled("", style) } else { Paragraph::default() };
                blocks.push(Arc::new(Block::Paragraph(p)));
            }
            let mut sections = self.tx.doc.sections.clone();
            let page = &mut sections[section].page;
            page.first_page_differs |= variant == HeaderVariant::First;
            let h = if footer { &mut page.footer } else { &mut page.header };
            match variant {
                HeaderVariant::Default => h.default = Some(blocks),
                HeaderVariant::First => h.first = Some(blocks),
                HeaderVariant::Even => h.even = Some(blocks),
            }
            self.tx.sections(sections);
        }
        let story = if footer { Story::Footer { section, variant } } else { Story::Header { section, variant } };
        if let Some(end) = access::story_edge(self.tx.doc, story, true) {
            self.sel = Range::caret(end);
        }
    }

    pub(crate) fn remove_header(&mut self, section: usize, footer: bool, variant: HeaderVariant) {
        let mut sections = self.tx.doc.sections.clone();
        let Some(s) = sections.get_mut(section) else { return };
        let h = if footer { &mut s.page.footer } else { &mut s.page.header };
        let removed = match variant {
            HeaderVariant::Default => h.default.take(),
            HeaderVariant::First => h.first.take(),
            HeaderVariant::Even => h.even.take(),
        };
        let Some(removed) = removed else { return };
        self.tx.sections(sections);
        self.drop_orphans(&Refs::of(&removed), &Refs::default());
        if matches!(self.sel.head.story, Story::Header { .. } | Story::Footer { .. }) {
            self.sel = Range::caret(crate::nav::sanitize(self.tx.doc, &Position::body(0, 0)));
        }
    }
}
