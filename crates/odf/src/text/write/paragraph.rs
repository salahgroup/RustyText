//! Paragraphs: their automatic style, and the text cut into spans, links and objects.

use super::prepare::{CHANGE, Span, Spans};
use super::{Writer, lists};
use crate::common::inset::{self, To};
use crate::common::xml::{Element, Node, parse_fragment};
use crate::common::{chars, paras};
use crate::text::names;
use rt_document::{CharProps, Inline, ListId, MarkKind, NoteKind, OBJECT, Paragraph, Run, SectionStart, StyleId, StyleKind};
use std::collections::BTreeMap;

/// Deepest nesting of notes, comments and frames written.
pub(super) const MAX_STORIES: usize = 16;

/// What the place of a paragraph adds to its style.
#[derive(Default, Clone)]
pub(super) struct Place {
    /// Master page to switch to, and the number of its first page.
    pub master: Option<(String, Option<u32>)>,
    pub section_start: Option<SectionStart>,
}

macro_rules! char_fields {
    ($($field:ident),*) => {
        /// The values of `of` for the properties that `by` sets too.
        fn set_in_both(of: &CharProps, by: &CharProps) -> CharProps {
            CharProps { $($field: if by.$field.is_some() { of.$field.clone() } else { None }),* }
        }
        /// What `props` says beyond `base`.
        fn beyond(props: &CharProps, base: &CharProps) -> CharProps {
            CharProps { $($field: if props.$field == base.$field { None } else { props.$field.clone() }),* }
        }
    };
}
char_fields!(
    font,
    font_asian,
    font_complex,
    size,
    bold,
    italic,
    underline,
    strike,
    double_strike,
    color,
    highlight,
    position,
    small_caps,
    all_caps,
    hidden,
    outline,
    shadow,
    spacing,
    scale,
    kerning,
    language
);

/// Text of a paragraph, with the white space rules of OpenDocument.
struct Text {
    space: bool,
    pending: usize,
}

impl Text {
    fn spaces(&mut self, to: &mut Element) {
        if self.pending > 0 {
            let count = (self.pending > 1).then(|| self.pending.to_string());
            to.push(Element::new("text:s").opt("text:c", count));
            self.pending = 0;
            self.space = false;
        }
    }

    fn write(&mut self, to: &mut Element, text: &str, last: bool) {
        for (i, c) in text.char_indices() {
            match c {
                // A space at the very end would be lost by some readers.
                ' ' if self.space || self.pending > 0 || (last && i + 1 == text.len()) => self.pending += 1,
                ' ' => {
                    to.text_node(" ");
                    self.space = true
                }
                '\t' | '\n' | '\u{2028}' => {
                    self.spaces(to);
                    to.push(Element::new(if c == '\t' { "text:tab" } else { "text:line-break" }));
                    self.space = false
                }
                '\r' => {}
                c => {
                    self.spaces(to);
                    to.text_node(c.encode_utf8(&mut [0; 4]));
                    self.space = false
                }
            }
        }
        self.spaces(to);
    }
}

impl Writer<'_> {
    fn level(&self, p: &Paragraph) -> u8 {
        let styled = self.doc.styles.chain(&p.style).iter().find_map(|s| s.para.outline_level);
        p.props.outline_level.or(styled).or(self.doc.styles.default_para.outline_level).unwrap_or(0).min(9)
    }

    /// The style name of the paragraph, automatic when it has formatting of its own.
    fn paragraph_style(&mut self, p: &Paragraph, common: &CharProps, place: &Place) -> String {
        let parent = self.style_name(&p.style, StyleKind::Paragraph);
        let parent = parent.unwrap_or_else(|| names::odf_name(&StyleId::normal().0, StyleKind::Paragraph));
        let mut style = Element::new("style:style").with("style:family", "paragraph").with("style:parent-style-name", parent.clone());
        let mut props = p.props.clone();
        props.outline_level = None;
        inset::convert(&mut props, &inset::inherited(&self.doc.styles, Some(&p.style)), To::File);
        let mut paragraph = paras::write(&props, &self.tabs_of(&p.style));
        if p.list.is_some_and(|l| !self.doc.lists.contains_key(&l.list)) {
            style.set("style:list-style-name", "")
        }
        if let Some((master, number)) = &place.master {
            style.set("style:master-page-name", master.clone());
            if let Some(n) = number {
                paragraph.set("style:page-number", n.to_string())
            }
        }
        if place.section_start == Some(SectionStart::NewColumn) {
            paragraph.set("fo:break-before", "column");
            style.set("rt:section-start", "NewColumn")
        }
        if matches!(p.inlines.first(), Some(Inline::ColumnBreak)) && p.text.starts_with(OBJECT) {
            paragraph.set("fo:break-before", "column")
        }
        let opening_only = p.text.chars().count() == 1;
        match p.inlines.last().filter(|_| p.text.ends_with(OBJECT)) {
            Some(Inline::PageBreak) => paragraph.set("fo:break-after", "page"),
            Some(Inline::ColumnBreak) if !opening_only => paragraph.set("fo:break-after", "column"),
            _ => {}
        }
        let mut text = chars::write(common);
        if let Some(h) = p.props.hyphenate {
            text.set("fo:hyphenate", h.to_string())
        }
        let plain = style.attrs.len() == 2 && paragraph.is_bare() && text.is_bare();
        if plain {
            return parent;
        }
        if !paragraph.is_bare() {
            style.push(paragraph)
        }
        if !text.is_bare() {
            style.push(text)
        }
        self.auto.intern("P", style)
    }

    fn text_style(&mut self, style: Option<&StyleId>, props: &CharProps) -> Option<String> {
        let parent = style.and_then(|s| self.style_name(s, StyleKind::Character));
        if props.is_empty() {
            return parent;
        }
        let mut e = Element::new("style:style").with("style:family", "text").opt("style:parent-style-name", parent);
        e.push(chars::write(props));
        Some(self.auto.intern("T", e))
    }

    /// The `text:p` or `text:h` element.
    pub(super) fn paragraph(&mut self, p: &Paragraph, spans: &Spans, place: &Place) -> Element {
        self.paragraph_as(p, p, spans, place)
    }

    /// Writes `p`, whose ranges are those found for `original`.
    pub(super) fn paragraph_as(&mut self, p: &Paragraph, original: &Paragraph, spans: &Spans, place: &Place) -> Element {
        // What the paragraph style may say must not override any run.
        let common = p.runs.iter().fold(p.mark.clone(), |all, run| set_in_both(&all, &run.props));
        let level = self.level(p);
        let mut out = Element::new(if level > 0 { "text:h" } else { "text:p" });
        out.set("text:style-name", self.paragraph_style(p, &common, place));
        if level > 0 {
            out.set("text:outline-level", level.to_string())
        }
        let marker = beyond(&p.mark, &common);
        if let Some(name) = self.text_style(None, &marker) {
            out.set("loext:marker-style-name", name)
        }
        let key = std::ptr::from_ref(original) as usize;
        self.content(p, key, &common, spans, &mut out);
        out
    }

    /// Elements placed between characters, by offset.
    fn events(&mut self, p: &Paragraph, key: usize, spans: &Spans) -> BTreeMap<usize, [Vec<Element>; 3]> {
        let mut events: BTreeMap<usize, [Vec<Element>; 3]> = BTreeMap::new();
        for (n, mark) in p.marks.iter().enumerate() {
            let span = spans.get(&(key, n));
            let Span { starts, ends, change } = span.cloned().unwrap_or(Span { starts: true, ends: true, change: None });
            let (start, end) = match &mark.kind {
                MarkKind::Link { .. } => continue,
                MarkKind::Bookmark { name } => {
                    let e = |tag: &str| Element::new(tag).with("text:name", name.clone());
                    if starts && ends && mark.range.is_empty() {
                        events.entry(mark.range.start).or_default()[1].push(e("text:bookmark"));
                        continue;
                    }
                    (e("text:bookmark-start"), e("text:bookmark-end"))
                }
                MarkKind::Comment(id) => {
                    let name = format!("rt-c{}", id.0);
                    let Some(start) = starts.then(|| self.annotation(*id, &name)).flatten() else {
                        if ends {
                            let end = Element::new("office:annotation-end").with("office:name", name);
                            events.entry(mark.range.end).or_default()[0].push(end);
                        }
                        continue;
                    };
                    if ends && mark.range.is_empty() {
                        events.entry(mark.range.start).or_default()[1].push(start);
                        continue;
                    }
                    (start, Element::new("office:annotation-end").with("office:name", name))
                }
                MarkKind::Revision(_) => {
                    let Some(id) = change else { continue };
                    let e = |tag: &str| Element::new(tag).with("text:change-id", id.clone());
                    (e("text:change-start"), e("text:change-end"))
                }
            };
            // A range without characters keeps its two ends together.
            let empty = starts && ends && mark.range.is_empty();
            if starts {
                events.entry(mark.range.start).or_default()[if empty { 1 } else { 2 }].push(start);
            }
            if ends {
                events.entry(mark.range.end).or_default()[usize::from(empty)].push(end);
            }
        }
        events
    }

    fn content(&mut self, p: &Paragraph, key: usize, common: &CharProps, spans: &Spans, out: &mut Element) {
        let mut events = self.events(p, key, spans);
        let links: Vec<(std::ops::Range<usize>, &str, &str)> = p
            .marks
            .iter()
            .filter_map(|m| match &m.kind {
                MarkKind::Link { url, title } if !m.range.is_empty() => Some((m.range.clone(), url.as_str(), title.as_str())),
                _ => None,
            })
            .collect();
        let mut cuts: Vec<usize> = events.keys().copied().chain([0, p.text.len()]).collect();
        cuts.extend(links.iter().flat_map(|l| [l.0.start, l.0.end]));
        cuts.extend(p.runs_with_ranges().map(|(r, _)| r.end));
        cuts.extend(p.text.match_indices(OBJECT).flat_map(|(i, _)| [i, i + OBJECT.len_utf8()]));
        cuts.retain(|c| p.text.is_char_boundary(*c));
        cuts.sort_unstable();
        cuts.dedup();
        let mut text = Text { space: true, pending: 0 };
        let mut runs = p.runs_with_ranges().peekable();
        let mut inlines = p.inlines.iter();
        let mut link: Option<(usize, Element)> = None;
        for (i, &at) in cuts.iter().enumerate() {
            let closes = link.as_ref().is_some_and(|l| l.0 <= at);
            let [ends, points, starts] = events.remove(&at).unwrap_or_default();
            let target = link.as_mut().map_or(&mut *out, |l| &mut l.1);
            ends.into_iter().for_each(|e| target.push(e));
            if closes && let Some((_, e)) = link.take() {
                out.push(e)
            }
            let target = link.as_mut().map_or(&mut *out, |l| &mut l.1);
            points.into_iter().for_each(|e| target.push(e));
            if link.is_none()
                && let Some((range, url, title)) = links.iter().find(|l| l.0.start <= at && at < l.0.end)
            {
                let mut a = Element::new("text:a").with("xlink:type", "simple").with("xlink:href", *url);
                if !title.is_empty() {
                    a.set("office:title", *title)
                }
                link = Some((range.end, a));
            }
            let target = link.as_mut().map_or(&mut *out, |l| &mut l.1);
            starts.into_iter().for_each(|e| target.push(e));
            let Some(&next) = cuts.get(i + 1) else { break };
            while runs.next_if(|r| r.0.end <= at).is_some() {}
            let run: Option<&Run> = runs.peek().map(|r| r.1);
            let segment = p.text.get(at..next).unwrap_or_default();
            let style = run.and_then(|r| self.text_style(r.style.as_ref(), &beyond(&r.props, common)));
            let object = segment.starts_with(OBJECT).then(|| inlines.next()).flatten();
            let mut holder = Element::new("text:span").opt("text:style-name", style.clone());
            let target = link.as_mut().map_or(&mut *out, |l| &mut l.1);
            // Plain text goes straight into the paragraph, the rest into a span.
            let destination = if style.is_some() { &mut holder } else { &mut *target };
            match object {
                Some(inline) => {
                    // An embedded object goes back into the frame of its picture, which follows it.
                    let object = inlines.as_slice().first().filter(|_| matches!(inline, Inline::Drawing(_)));
                    let written = self.inline(inline, destination);
                    if let Some(Inline::Unknown { format, xml, .. }) = object
                        && format == "odf-object"
                        && let Some(Node::Element(frame)) = destination.children.last_mut()
                    {
                        let mut holder = Element::default();
                        if self.restore(xml, &mut holder) {
                            frame.children.splice(0..0, holder.children);
                        }
                    }
                    if written {
                        text.space = false;
                    }
                }
                None => text.write(destination, segment, next == p.text.len()),
            }
            if style.is_some() {
                match target.children.last_mut() {
                    Some(Node::Element(last)) if last.name == holder.name && last.attrs == holder.attrs => {
                        for node in holder.children {
                            match node {
                                Node::Text(t) => last.text_node(&t),
                                node => last.children.push(node),
                            }
                        }
                    }
                    _ => target.push(holder),
                }
            }
        }
        if let Some((_, e)) = link {
            out.push(e)
        }
    }

    /// Writes an object; false when nothing was written.
    fn inline(&mut self, inline: &Inline, to: &mut Element) -> bool {
        match inline {
            Inline::Drawing(d) => {
                let e = self.drawing(d);
                to.push(e)
            }
            Inline::Field(f) => {
                let e = self.field(f);
                to.push(e)
            }
            Inline::Note(id) => {
                let Some(note) = self.doc.notes.get(id).filter(|_| self.depth < MAX_STORIES) else { return false };
                let class = if note.kind == NoteKind::Endnote { "endnote" } else { "footnote" };
                let number = self.doc.notes.range(..*id).filter(|n| n.1.kind == note.kind).count() + 1;
                let mut citation = Element::new("text:note-citation").opt("text:label", note.custom.clone());
                let settings = if note.kind == NoteKind::Endnote { &self.doc.settings.endnotes } else { &self.doc.settings.footnotes };
                let shown = u32::try_from(number).unwrap_or(1).saturating_add(settings.start.saturating_sub(1));
                citation.text_node(&note.custom.clone().unwrap_or_else(|| settings.format.write(shown)));
                let mut body = Element::new("text:note-body");
                self.story(&note.blocks, &mut body);
                let mut e = Element::new("text:note").with("text:id", format!("ftn{}", id.0)).with("text:note-class", class);
                e.push(citation);
                e.push(body);
                to.push(e)
            }
            Inline::Unknown { format, xml, .. } if format == CHANGE => {
                to.push(Element::new("text:change").with("text:change-id", xml.clone()))
            }
            Inline::Unknown { format, xml, .. } if format == "odf" => return self.restore(xml, to),
            Inline::Unknown { format, .. } if format == "odf-wrapper" || format == "odf-object" => return false,
            Inline::Unknown { fallback, .. } => {
                let mut text = Text { space: false, pending: 0 };
                text.write(to, fallback, false);
            }
            Inline::PageBreak | Inline::ColumnBreak => return false,
        }
        true
    }

    /// Puts back an element the reader kept, with its automatic styles.
    fn restore(&mut self, xml: &str, to: &mut Element) -> bool {
        let Ok(fragment) = parse_fragment(xml) else { return false };
        let Some(wrapper) = fragment.child("rt:unknown") else { return false };
        let mut written = false;
        for e in wrapper.elements() {
            if e.name == "rt:styles" {
                e.elements().for_each(|s| self.auto.keep(s.clone()))
            } else {
                to.push(e.clone());
                written = true;
            }
        }
        written
    }

    fn annotation(&mut self, id: rt_document::CommentId, name: &str) -> Option<Element> {
        let comment = self.doc.comments.get(&id).filter(|_| self.depth < MAX_STORIES)?;
        let parent = comment.parent.map(|p| format!("rt-c{}", p.0));
        let mut e = Element::new("office:annotation")
            .with("office:name", name)
            .opt("loext:parent-name", parent)
            .opt("loext:resolved", comment.resolved.then_some("true"));
        for (tag, value) in [("dc:creator", &comment.author), ("dc:date", &comment.date), ("meta:creator-initials", &comment.initials)] {
            if !value.is_empty() {
                let mut child = Element::new(tag);
                child.text_node(value);
                e.push(child)
            }
        }
        let blocks = comment.blocks.clone();
        self.story(&blocks, &mut e);
        Some(e)
    }

    /// `p` without its indent, when it can follow an item of `list` as part of it: the reader gives the
    /// indent of the level back to such a paragraph.
    pub(super) fn continuation(&self, p: &Paragraph, list: ListId, level: u8) -> Option<Paragraph> {
        let styled = self.doc.styles.chain(&p.style).iter().any(|s| s.list.is_some());
        let indent = self.doc.lists.get(&list)?.levels.get(usize::from(level))?.para.indent_start?;
        (p.list.is_none() && !styled && p.props.indent_start == Some(indent)).then(|| {
            let mut p = p.clone();
            p.props.indent_start = None;
            p
        })
    }

    /// The paragraphs `p.list` puts in a list.
    pub(super) fn item(&self, p: &Paragraph, element: Element) -> Result<lists::Item, Element> {
        match p.list.filter(|l| l.list.0 != 0 && self.doc.lists.contains_key(&l.list)) {
            Some(list) => Ok(lists::Item { level: list.level.min(8), restart: list.restart, paragraph: element, more: Vec::new() }),
            None => Err(element),
        }
    }
}
