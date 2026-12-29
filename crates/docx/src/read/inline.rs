//! Paragraphs and what their children mean.

use super::body::sdt_properties;
use super::builder::Builder;
use super::props::{char_props, para_props};
use super::{Reader, alternate, field};
use crate::keep::{self, marker};
use crate::values::{int, on, twips};
use crate::xml::{self, Element};
use rt_core::{Length, Result};
use rt_document::{Block, CharProps, DropCap, Inline, MarkKind, Paragraph, Revision, RevisionKind, StyleId};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RangeId {
    Bookmark(i64),
    Comment(rt_document::CommentId),
}

/// A bookmark or comment range not yet closed.
pub(super) struct OpenRange {
    id: RangeId,
    kind: MarkKind,
    /// Start in the current paragraph.
    start: usize,
}

const MAX_OPEN_RANGES: usize = 200;

pub(super) fn revision(e: &Element, kind: RevisionKind) -> Revision {
    let text = |k| e.attr(k).unwrap_or_default().to_owned();
    Revision { kind, author: text("w:author"), date: text("w:date") }
}

/// The tracked insertion or deletion a `w:rPr` of a paragraph mark or a `w:trPr` declares.
pub(super) fn tracked(properties: &Element) -> Option<Revision> {
    properties.elements().find_map(|e| match e.name.as_str() {
        "w:ins" | "w:moveTo" => Some(revision(e, RevisionKind::Insertion)),
        "w:del" | "w:moveFrom" => Some(revision(e, RevisionKind::Deletion)),
        _ => None,
    })
}

/// `w:pPr` children the model has no field for.
fn extra_properties(ppr: &Element) -> Option<Element> {
    let mut extra = Element::new("w:pPr");
    ppr.elements().filter(|e| e.name == "w:pPrChange").for_each(|e| extra.push(e.clone()));
    (!extra.children.is_empty()).then_some(extra)
}

impl Reader<'_> {
    pub(super) fn push_revision(&mut self, e: &Element) {
        let kind = if matches!(e.name.as_str(), "w:del" | "w:moveFrom") { RevisionKind::Deletion } else { RevisionKind::Insertion };
        if self.story.revisions.len() < 8 {
            self.story.revisions.push(revision(e, kind));
        } else {
            let top = self.story.revisions.last().cloned();
            self.story.revisions.extend(top);
        }
    }

    /// Identity and kind of the range a start or end element speaks of.
    fn range_of(&mut self, e: &Element) -> Option<(RangeId, MarkKind)> {
        let number = e.attr("w:id").and_then(int)?;
        if e.name.starts_with("w:bookmark") {
            let name = e.attr("w:name").unwrap_or_default().to_owned();
            return Some((RangeId::Bookmark(number), MarkKind::Bookmark { name }));
        }
        let id = *self.comments.get(&number)?;
        self.ranged.insert(id);
        Some((RangeId::Comment(id), MarkKind::Comment(id)))
    }

    fn open_range(&mut self, e: &Element, at: usize) {
        if e.attr("w:name") == Some("_GoBack") || self.story.ranges.len() >= MAX_OPEN_RANGES {
            return;
        }
        if let Some((id, kind)) = self.range_of(e) {
            self.story.ranges.push(OpenRange { id, kind, start: at });
        }
    }

    fn close_range(&mut self, e: &Element) -> Option<OpenRange> {
        let (id, _) = self.range_of(e)?;
        let index = self.story.ranges.iter().position(|r| r.id == id)?;
        Some(self.story.ranges.remove(index))
    }

    /// A range boundary that sits between two paragraphs.
    pub(super) fn range_between(&mut self, e: &Element) {
        if e.name.ends_with("Start") {
            self.open_range(e, 0);
        } else {
            self.close_range(e);
        }
    }

    fn range_inside(&mut self, b: &mut Builder, e: &Element) {
        if e.name.ends_with("Start") {
            self.open_range(e, b.len());
        } else if let Some(range) = self.close_range(e) {
            b.mark(range.start..b.len(), range.kind);
        }
    }

    fn paragraph_style(&mut self, p: &mut Paragraph, ppr: &Element) {
        p.style = ppr.child_val("w:pStyle").map_or_else(StyleId::normal, |v| self.styles.id(v));
        p.props = para_props(ppr, &self.theme);
        if let Some(num) = ppr.child("w:numPr") {
            let get = |n| num.child_val(n).and_then(int);
            let style_list = self.styles.sheet.chain(&p.style).iter().find_map(|s| s.list);
            p.list = self.numbering.reference(get("w:numId"), get("w:ilvl"), style_list);
        }
        if let Some(rpr) = ppr.child("w:rPr") {
            p.mark = self.run_properties(rpr, &p.style).1;
            p.mark_revision = tracked(rpr);
        }
    }

    pub(super) fn paragraph(&mut self, e: &Element) -> Result<Paragraph> {
        self.paragraphs += 1;
        let number = self.paragraphs;
        let mut b = Builder { revisions: self.story.revisions.clone(), ..Builder::default() };
        let ppr = e.child("w:pPr");
        if let Some(ppr) = ppr {
            self.paragraph_style(&mut b.p, ppr);
        }
        self.story.ranges.iter_mut().for_each(|r| r.start = 0);
        for child in e.elements() {
            self.inline(&mut b, child, number)?;
        }
        if let Some(mut extra) = ppr.and_then(extra_properties) {
            keep::detach(&mut extra, self.package, &self.rels, &mut self.parts)?;
            let xml = xml::fragment(&extra, &self.namespaces);
            b.inline(Inline::Unknown { format: marker::PPR.into(), xml, fallback: String::new() }, None, &CharProps::default());
        }
        for range in &self.story.ranges {
            b.mark(range.start..b.len(), range.kind.clone());
        }
        Ok(b.finish())
    }

    /// A paragraph of the body or of a container, with drop capitals joined to the text they begin.
    pub(super) fn paragraph_block(&mut self, e: &Element, out: &mut Vec<Arc<Block>>, cap: &mut Option<Paragraph>) -> Result<()> {
        let mut p = self.paragraph(e)?;
        let ppr = e.child("w:pPr");
        if let Some(frame) = ppr.and_then(|p| p.child("w:framePr")).filter(|f| f.attr("w:dropCap").is_some_and(|v| v != "none")) {
            let lines = frame.attr("w:lines").and_then(int).map_or(3, |v| v.clamp(1, 10) as u8);
            let distance = frame.attr("w:hSpace").and_then(twips).unwrap_or(Length::ZERO);
            p.props.drop_cap = Some(DropCap { lines, chars: p.text.chars().count().clamp(1, 255) as u8, distance });
            out.extend(cap.replace(p).map(|p| Arc::new(Block::Paragraph(p))));
            return Ok(());
        }
        if let Some(initial) = cap.take() {
            p = join_drop_cap(initial, p);
        }
        out.push(Arc::new(Block::Paragraph(p)));
        if self.depth == 0 {
            self.section_end = ppr.and_then(|p| p.child("w:sectPr")).cloned();
        }
        Ok(())
    }

    fn keep_in_paragraph(&mut self, b: &mut Builder, e: &Element) -> Result<()> {
        let mut copy = e.clone();
        keep::detach(&mut copy, self.package, &self.rels, &mut self.parts)?;
        let xml = xml::fragment(&copy, &self.namespaces);
        let fallback = text_of(e);
        b.inline(Inline::Unknown { format: marker::PARAGRAPH.into(), xml, fallback }, None, &CharProps::default());
        Ok(())
    }

    fn inline_sdt(&mut self, b: &mut Builder, e: &Element, paragraph: usize) -> Result<()> {
        let unknown = |format: &str, xml: String| Inline::Unknown { format: format.into(), xml, fallback: String::new() };
        let props = CharProps::default();
        b.inline(unknown(marker::SDT_START, sdt_properties(e, &self.namespaces)), None, &props);
        for child in e.child("w:sdtContent").into_iter().flat_map(Element::elements) {
            self.inline(b, child, paragraph)?;
        }
        b.inline(unknown(marker::SDT_END, String::new()), None, &props);
        Ok(())
    }

    fn hyperlink(&mut self, b: &mut Builder, e: &Element, paragraph: usize) -> Result<()> {
        let start = b.len();
        e.elements().try_for_each(|c| self.inline(b, c, paragraph))?;
        let mut url = e.attr("r:id").and_then(|id| self.rels.get(id)).map_or(String::new(), |r| r.target.clone());
        if let Some(anchor) = e.attr("w:anchor") {
            url = format!("{url}#{anchor}");
        }
        if !url.is_empty() {
            b.mark(start..b.len(), MarkKind::Link { url, title: e.attr("w:tooltip").unwrap_or_default().into() });
        }
        Ok(())
    }

    fn simple_field(&mut self, b: &mut Builder, e: &Element, paragraph: usize) -> Result<()> {
        let (start, inlines) = (b.len(), b.p.inlines.len());
        e.elements().try_for_each(|c| self.inline(b, c, paragraph))?;
        let locked = e.attr("w:fldLock").is_some_and(|v| on(Some(v)));
        field::finish(b, e.attr("w:instr").unwrap_or_default(), locked, start, inlines, (None, CharProps::default()));
        Ok(())
    }

    /// One child of a paragraph, or of an element that wraps runs.
    pub(super) fn inline(&mut self, b: &mut Builder, e: &Element, paragraph: usize) -> Result<()> {
        match e.name.as_str() {
            "w:r" => self.run(b, e, paragraph)?,
            "w:hyperlink" => self.hyperlink(b, e, paragraph)?,
            "w:ins" | "w:del" | "w:moveFrom" | "w:moveTo" => {
                self.push_revision(e);
                b.revisions.clone_from(&self.story.revisions);
                let result = e.elements().try_for_each(|c| self.inline(b, c, paragraph));
                self.story.revisions.pop();
                b.revisions.clone_from(&self.story.revisions);
                result?;
            }
            "w:fldSimple" => self.simple_field(b, e, paragraph)?,
            "w:sdt" => self.inline_sdt(b, e, paragraph)?,
            "w:smartTag" | "w:customXml" | "w:dir" | "w:bdo" => e.elements().try_for_each(|c| self.inline(b, c, paragraph))?,
            "mc:AlternateContent" => {
                for c in alternate(e).into_iter().flat_map(Element::elements) {
                    self.inline(b, c, paragraph)?;
                }
            }
            "w:bookmarkStart" | "w:bookmarkEnd" | "w:commentRangeStart" | "w:commentRangeEnd" => self.range_inside(b, e),
            "w:pPr" | "w:proofErr" | "w:permStart" | "w:permEnd" => {}
            "w:moveFromRangeStart" | "w:moveFromRangeEnd" | "w:moveToRangeStart" | "w:moveToRangeEnd" => {}
            _ => self.keep_in_paragraph(b, e)?,
        }
        Ok(())
    }

    /// Character style and formatting of a `w:rPr`, inside a paragraph of style `paragraph`.
    pub(super) fn run_properties(&mut self, rpr: &Element, paragraph: &StyleId) -> (Option<StyleId>, CharProps) {
        let (mut props, style) = char_props(rpr, &self.theme);
        let style = style.map(|s| self.styles.id(s));
        if let Some(up) = super::props::raise(rpr) {
            props.position = Some(self.raised(up, paragraph, style.as_ref(), &props));
        }
        (style, props)
    }
}

/// Text of the `w:t` and `m:t` elements below `e`, as a stand-in for what cannot be shown.
pub(super) fn text_of(e: &Element) -> String {
    if e.name == "w:t" || e.name == "m:t" {
        return e.text();
    }
    e.elements().map(text_of).collect()
}

/// Puts the initial back in front of the text it was split from.
fn join_drop_cap(initial: Paragraph, rest: Paragraph) -> Paragraph {
    let mut out = rest;
    let shift = initial.text.len();
    out.props.drop_cap = initial.props.drop_cap;
    out.text.insert_str(0, &initial.text);
    let mut runs = initial.runs;
    runs.append(&mut out.runs);
    out.runs = runs;
    let mut inlines = initial.inlines;
    inlines.append(&mut out.inlines);
    out.inlines = inlines;
    out.marks.iter_mut().for_each(|m| m.range = m.range.start + shift..m.range.end + shift);
    out.normalize();
    out
}
