//! `w:p`: cutting the text into runs, and placing ranges, links, revisions and markers around them.

use super::assemble::{Item, assemble};
use super::props::{ParagraphExtras, paragraph_properties, run_properties, val};
use super::ranges::{self, Key};
use super::styles::numbering_properties;
use super::{OFFICE, Writer};
use crate::keep::marker;
use crate::xml::{self, Element, Node};
use rt_core::Result;
use rt_document::{CharProps, Inline, Mark, MarkKind, OBJECT, Paragraph, Revision, RevisionKind, StyleId};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Text as `w:t` and the elements that stand for special characters.
pub(super) fn text_elements(text: &str, tag: &str) -> Vec<Element> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let flush = |plain: &mut String, out: &mut Vec<Element>| {
        if !plain.is_empty() {
            out.push(Element::new(tag).with("xml:space", "preserve").text_node(std::mem::take(plain)));
        }
    };
    for c in text.chars() {
        let element = match c {
            '\t' => Element::new("w:tab"),
            '\u{2028}' | '\n' => Element::new("w:br"),
            '\u{2011}' => Element::new("w:noBreakHyphen"),
            '\u{00AD}' => Element::new("w:softHyphen"),
            c => {
                plain.push(c);
                continue;
            }
        };
        flush(&mut plain, &mut out);
        out.push(element);
    }
    flush(&mut plain, &mut out);
    out
}

pub(super) fn run(properties: &Element, content: impl IntoIterator<Item = Element>) -> Element {
    let mut r = Element::new("w:r");
    r.push_used(properties.clone());
    content.into_iter().for_each(|c| r.push(c));
    r
}

pub(super) fn field_char(kind: &str) -> Element {
    Element::new("w:fldChar").with("w:fldCharType", kind)
}

/// The runs that open a complex field up to its result.
pub(super) fn field_opening(properties: &Element, instruction: &str, locked: bool, deleted: bool) -> Vec<Element> {
    let tag = if deleted { "w:delInstrText" } else { "w:instrText" };
    let text = Element::new(tag).with("xml:space", "preserve").text_node(format!(" {instruction} "));
    let mut begin = field_char("begin");
    if locked {
        begin = begin.with("w:fldLock", 1);
    }
    vec![run(properties, [begin]), run(properties, [text]), run(properties, [field_char("separate")])]
}

/// Splits a paragraph at byte `at`, which must be a character boundary.
fn split(p: &Paragraph, at: usize) -> (Paragraph, Paragraph) {
    let (mut head, mut tail) = (p.clone(), p.clone());
    head.text = p.text.get(..at).unwrap_or_default().to_owned();
    tail.text = p.text.get(at..).unwrap_or_default().to_owned();
    let inlines = head.text.matches(OBJECT).count().min(p.inlines.len());
    head.inlines.truncate(inlines);
    tail.inlines.drain(..inlines);
    tail.runs.clear();
    for (range, run) in p.runs_with_ranges().filter(|(r, _)| r.end > at) {
        let mut run = run.clone();
        run.len = range.end - range.start.max(at);
        tail.runs.push(run);
    }
    head.normalize();
    head.marks.retain(|m| m.range.start < at);
    tail.marks.retain(|m| m.range.end > at || m.range.start >= at);
    tail.marks.iter_mut().for_each(|m| m.range = m.range.start.saturating_sub(at)..m.range.end - at);
    (head, tail)
}

/// Every offset where something changes.
fn cuts(p: &Paragraph) -> BTreeSet<usize> {
    let mut cuts = BTreeSet::from([0, p.text.len()]);
    cuts.extend(p.runs_with_ranges().map(|(r, _)| r.end));
    cuts.extend(p.marks.iter().flat_map(|m| [m.range.start, m.range.end]));
    cuts.extend(p.text.match_indices(OBJECT).flat_map(|(i, o)| [i, i + o.len()]));
    cuts.retain(|c| p.text.is_char_boundary(*c));
    cuts
}

/// The marks of a paragraph by where they start and end, so that each cut costs only its own.
#[derive(Default)]
struct Marks<'a> {
    starting: HashMap<usize, Vec<(usize, &'a Mark)>>,
    ending: HashMap<usize, Vec<(usize, &'a Mark)>>,
    /// Revisions and links covering the current position, by index in the paragraph.
    active: BTreeMap<usize, &'a Mark>,
}

impl<'a> Marks<'a> {
    fn new(p: &'a Paragraph) -> Self {
        let mut out = Self::default();
        for (i, mark) in p.marks.iter().enumerate() {
            out.starting.entry(mark.range.start).or_default().push((i, mark));
            out.ending.entry(mark.range.end).or_default().push((i, mark));
        }
        out
    }

    fn move_to(&mut self, at: usize) {
        for (i, _) in self.ending.get(&at).into_iter().flatten() {
            self.active.remove(i);
        }
        for &(i, mark) in self.starting.get(&at).into_iter().flatten() {
            if mark.range.end > at && matches!(mark.kind, MarkKind::Revision(_) | MarkKind::Link { .. }) {
                self.active.insert(i, mark);
            }
        }
    }

    fn link(&self) -> Option<MarkKind> {
        self.active.values().take(16).find(|m| matches!(m.kind, MarkKind::Link { .. })).map(|m| m.kind.clone())
    }

    /// The tracked insertions and deletions in force, and the format change.
    fn revisions(&self) -> (Vec<Revision>, Option<Revision>) {
        let all = self.active.values().filter_map(|m| match &m.kind {
            MarkKind::Revision(r) => Some(r),
            _ => None,
        });
        let (format, wraps): (Vec<&Revision>, Vec<&Revision>) = all.take(16).partition(|r| matches!(r.kind, RevisionKind::Format(..)));
        (wraps.into_iter().cloned().collect(), format.first().map(|r| (*r).clone()))
    }
}

fn keys(marks: &HashMap<usize, Vec<(usize, &Mark)>>, at: usize, wanted: impl Fn(&Mark) -> bool) -> Vec<Key> {
    marks.get(&at).into_iter().flatten().filter(|m| wanted(m.1)).filter_map(|m| ranges::key(&m.1.kind)).collect()
}

impl Writer<'_> {
    fn style_name(&self, id: &StyleId) -> Option<String> {
        self.document.styles.styles.contains_key(id).then(|| id.0.clone())
    }

    fn run_properties_of(&mut self, p: &Paragraph, style: Option<&StyleId>, props: &CharProps, change: Option<&Revision>) -> Element {
        let size = self.document.char_format(p, &rt_document::Run { len: 0, style: style.cloned(), props: props.clone() }).size;
        let style = style.and_then(|s| self.style_name(s));
        for font in [&props.font, &props.font_asian, &props.font_complex].into_iter().flatten() {
            if !self.fonts.contains(font) {
                self.fonts.insert(font.clone());
            }
        }
        let mut rpr = run_properties(props, style.as_deref(), size);
        if let Some(Revision { kind: RevisionKind::Format(old, before), author, date }) = change {
            let before = before.as_ref().and_then(|s| self.style_name(s));
            let old = run_properties(old, before.as_deref(), size);
            rpr.push(self.revision_element("w:rPrChange", author, date).child_el(old));
        }
        rpr
    }

    pub(super) fn revision_element(&mut self, element: &str, author: &str, date: &str) -> Element {
        let e = Element::new(element).with("w:id", self.next_id()).with("w:author", author);
        if date.is_empty() { e } else { e.with("w:date", date) }
    }

    /// `w:ins` or `w:del` saying that a paragraph mark or a row is a tracked change.
    pub(super) fn tracked(&mut self, revision: &Revision) -> Element {
        let tag = if matches!(revision.kind, RevisionKind::Deletion) { "w:del" } else { "w:ins" };
        self.revision_element(tag, &revision.author, &revision.date)
    }

    /// Range starts and ends that fall at offset `at`, the ends first.
    fn boundaries(&mut self, p: &Paragraph, marks: &Marks, at: usize, items: &mut Vec<Item>) {
        for key in keys(&marks.ending, at, |m| m.range.start < at) {
            if self.ranges.ends_in(&key, p.id) {
                self.range_end(&key, items);
            }
        }
        for key in keys(&marks.starting, at, |m| m.range.end == at) {
            if self.ranges.starts_in(&key, p.id) {
                self.range_start(&key, items);
            }
            if self.ranges.ends_in(&key, p.id) {
                self.range_end(&key, items);
            }
        }
        for key in keys(&marks.starting, at, |m| m.range.end > at) {
            if self.ranges.starts_in(&key, p.id) {
                self.range_start(&key, items);
            }
        }
    }

    /// False for a boundary already written, or of a comment that no longer exists.
    fn first_time(&mut self, end: bool, key: &Key) -> bool {
        let gone = matches!(key, Key::Comment(id) if !self.document.comments.contains_key(id));
        !gone && self.written.insert((end, key.clone()))
    }

    fn range_start(&mut self, key: &Key, items: &mut Vec<Item>) {
        if !self.first_time(false, key) {
            return;
        }
        let e = match key {
            Key::Bookmark(name) => {
                let id = self.bookmark_id(name);
                Element::new("w:bookmarkStart").with("w:id", id).with("w:name", name)
            }
            Key::Comment(id) => {
                // Replies cover the same text as the comment they answer.
                for reply in self.replies(*id) {
                    self.range_start(&Key::Comment(reply), items);
                }
                Element::new("w:commentRangeStart").with("w:id", id.0)
            }
        };
        items.push(Item::Between(e));
    }

    fn range_end(&mut self, key: &Key, items: &mut Vec<Item>) {
        if !self.first_time(true, key) {
            return;
        }
        match key {
            Key::Bookmark(name) => {
                let id = self.bookmark_id(name);
                items.push(Item::Between(Element::new("w:bookmarkEnd").with("w:id", id)));
            }
            Key::Comment(id) => {
                items.push(Item::Between(Element::new("w:commentRangeEnd").with("w:id", id.0)));
                items.push(Item::Between(self.comment_reference(*id)));
                for reply in self.replies(*id) {
                    self.range_end(&Key::Comment(reply), items);
                }
            }
        }
    }

    pub(super) fn comment_reference(&mut self, id: rt_document::CommentId) -> Element {
        let mut rpr = Element::new("w:rPr");
        if let Some(style) = self.style_name(&StyleId("CommentReference".into())) {
            rpr.push(val("w:rStyle", style));
        }
        run(&rpr, [Element::new("w:commentReference").with("w:id", id.0)])
    }

    fn note_reference(&mut self, id: rt_document::NoteId, mut rpr: Element) -> Option<Element> {
        let (kind, number) = *self.note_ids.get(&id)?;
        let note = self.document.notes.get(&id)?;
        let tag = match kind {
            rt_document::NoteKind::Footnote => "w:footnoteReference",
            rt_document::NoteKind::Endnote => "w:endnoteReference",
        };
        // A reference created without any formatting takes the style that raises it, if there is one.
        let style = match kind {
            rt_document::NoteKind::Footnote => "FootnoteReference",
            rt_document::NoteKind::Endnote => "EndnoteReference",
        };
        if rpr.children.is_empty()
            && let Some(style) = self.style_name(&StyleId(style.into()))
        {
            rpr.push(val("w:rStyle", style));
        }
        let mut reference = Element::new(tag).with("w:id", number);
        let mut content = Vec::new();
        if let Some(sign) = &note.custom {
            reference = reference.with("w:customMarkFollows", 1);
            content = text_elements(sign, "w:t");
        }
        content.insert(0, reference);
        Some(run(&rpr, content))
    }

    fn kept(&mut self, xml: &str) -> Result<Element> {
        let mut element = xml::parse_fragment(xml)?;
        self.attach(&mut element);
        self.renumber(&mut element);
        Ok(element)
    }

    /// Kept XML brings identifiers of its old file, which may now belong to something else.
    fn renumber(&mut self, element: &mut Element) {
        let key = match element.name.as_str() {
            "wp:docPr" => "id",
            "w:pPrChange" | "w:rPrChange" | "w:ins" | "w:del" | "w:moveFrom" | "w:moveTo" => "w:id",
            _ => "",
        };
        // Only a copy changes: an identifier met once stays what it was.
        if let Some(i) = element.attrs.iter().position(|a| a.0 == key)
            && !self.kept_ids.insert(element.attrs[i].1.clone())
        {
            element.attrs[i].1 = self.next_id().to_string();
        }
        for child in &mut element.children {
            if let Node::Element(e) = child {
                self.renumber(e);
            }
        }
    }

    fn marker_items(&mut self, format: &str, xml: &str, rpr: &Element, deleted: bool, items: &mut Vec<Item>) -> Result<bool> {
        match format {
            marker::RUN => {
                let kept = self.kept(xml)?;
                items.push(Item::Run(run(rpr, [kept])));
            }
            marker::PARAGRAPH => items.push(Item::Run(self.kept(xml)?)),
            marker::SDT_START => items.push(Item::OpenControl(self.kept(xml)?)),
            marker::SDT_END => items.push(Item::CloseControl),
            marker::FIELD_START => field_opening(rpr, xml, false, deleted).into_iter().for_each(|r| items.push(Item::Run(r))),
            marker::FIELD_END => items.push(Item::Run(run(rpr, [field_char("end")]))),
            // Handled with the blocks and the paragraph properties.
            marker::BLOCK_SDT_START | marker::BLOCK_SDT_END | marker::PPR => {}
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn inline(&mut self, inline: &Inline, rpr: &Element, deleted: bool, items: &mut Vec<Item>) -> Result<()> {
        let text = if deleted { "w:delText" } else { "w:t" };
        match inline {
            Inline::PageBreak => items.push(Item::Run(run(rpr, [Element::new("w:br").with("w:type", "page")]))),
            Inline::ColumnBreak => items.push(Item::Run(run(rpr, [Element::new("w:br").with("w:type", "column")]))),
            Inline::Note(id) => items.extend(self.note_reference(*id, rpr.clone()).map(Item::Run)),
            Inline::Drawing(d) => items.extend(self.drawing(d)?.map(|e| Item::Run(run(rpr, [e])))),
            Inline::Field(f) => {
                let locked =
                    matches!(f.kind, rt_document::FieldKind::Date { fixed: true, .. } | rt_document::FieldKind::Time { fixed: true, .. });
                let instruction = crate::fields::instruction(&f.kind);
                field_opening(rpr, &instruction, locked, deleted).into_iter().for_each(|r| items.push(Item::Run(r)));
                items.push(Item::Run(run(rpr, text_elements(&f.result, text))));
                items.push(Item::Run(run(rpr, [field_char("end")])));
            }
            Inline::Unknown { format, xml, fallback } => {
                // Markup of another format cannot go in: only its text does.
                if !self.marker_items(format, xml, rpr, deleted, items)? && !fallback.is_empty() {
                    items.push(Item::Run(run(rpr, text_elements(fallback, text))));
                }
            }
        }
        Ok(())
    }

    /// The runs and markers of a paragraph, in order.
    fn items(&mut self, p: &Paragraph) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        let cuts: Vec<usize> = cuts(p).into_iter().collect();
        let mut runs = p.runs_with_ranges().peekable();
        let mut inlines = p.inlines.iter();
        let mut marks = Marks::new(p);
        for (i, &at) in cuts.iter().enumerate() {
            self.boundaries(p, &marks, at, &mut items);
            marks.move_to(at);
            let Some(&end) = cuts.get(i + 1) else { break };
            while runs.next_if(|(r, _)| r.end <= at).is_some() {}
            let Some((_, format)) = runs.peek().cloned() else { break };
            let (wraps, change) = marks.revisions();
            let deleted = wraps.iter().any(|r| matches!(r.kind, RevisionKind::Deletion));
            let rpr = self.run_properties_of(p, format.style.as_ref(), &format.props, change.as_ref());
            items.push(Item::Context { link: marks.link(), revisions: wraps });
            let text = p.text.get(at..end).unwrap_or_default();
            if text.starts_with(OBJECT) {
                if let Some(inline) = inlines.next() {
                    self.inline(inline, &rpr, deleted, &mut items)?;
                }
            } else {
                items.push(Item::Run(run(&rpr, text_elements(text, if deleted { "w:delText" } else { "w:t" }))));
            }
        }
        Ok(items)
    }

    fn properties_of(&mut self, p: &Paragraph, section: Option<Element>) -> Result<Element> {
        let mark_size = self.document.mark_format(p).size;
        let mut mark = run_properties(&p.mark, None, mark_size);
        if let Some(revision) = &p.mark_revision {
            // It comes first among the properties of the mark.
            let tracked = self.tracked(revision);
            mark.children.insert(0, Node::Element(tracked));
        }
        let mut change = None;
        for inline in &p.inlines {
            let Inline::Unknown { format, xml, .. } = inline else { continue };
            if format != marker::PPR {
                continue;
            }
            let mut extra = self.kept(xml)?;
            for child in std::mem::take(&mut extra.children) {
                if let Node::Element(e) = child {
                    change = Some(e);
                }
            }
        }
        // A list that was removed must not be referred to.
        let known = |l: &rt_document::ListRef| l.list.0 == 0 || self.document.lists.contains_key(&l.list);
        let numbering = p.list.filter(known).map(|l| numbering_properties(&l, self.number_of(&l)));
        let style = self.style_name(&p.style).filter(|_| p.style != StyleId::normal());
        let extras = ParagraphExtras { style, numbering, mark: Some(mark), section, change, frame: None };
        Ok(paragraph_properties(&p.props, extras))
    }

    fn plain_paragraph(&mut self, p: &Paragraph, section: Option<Element>) -> Result<Element> {
        let mut e = Element::new("w:p");
        e.push_used(self.properties_of(p, section)?);
        let items = self.items(p)?;
        for child in assemble(self, items, &format!("{OFFICE}hyperlink"))? {
            e.push(child);
        }
        Ok(e)
    }

    /// One paragraph of the model; a drop capital makes two in the file.
    pub(super) fn paragraph(&mut self, p: &Paragraph, section: Option<Element>) -> Result<Vec<Element>> {
        let Some(cap) = p.props.drop_cap else { return Ok(vec![self.plain_paragraph(p, section)?]) };
        let at = p.text.char_indices().nth(usize::from(cap.chars)).map_or(p.text.len(), |(i, _)| i);
        let (head, mut tail) = split(p, at);
        tail.props.drop_cap = None;
        let frame = Element::new("w:framePr")
            .with("w:dropCap", "drop")
            .with("w:lines", cap.lines)
            .with("w:hSpace", cap.distance.to_twips().max(0))
            .with("w:wrap", "around")
            .with("w:vAnchor", "text")
            .with("w:hAnchor", "text");
        let style = self.style_name(&head.style);
        let extras = ParagraphExtras { style, frame: Some(frame), ..Default::default() };
        let mut first = Element::new("w:p").child_el(paragraph_properties(&Default::default(), extras));
        let items = self.items(&head)?;
        assemble(self, items, &format!("{OFFICE}hyperlink"))?.into_iter().for_each(|c| first.push(c));
        let mut out = vec![first];
        out.push(self.plain_paragraph(&tail, section)?);
        Ok(out)
    }
}
