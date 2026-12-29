//! Paragraphs and what they hold: spans, links, bookmarks, comments, notes and objects.

use super::{Reader, Sink};
use crate::common::chars::clip;
use crate::common::xml::{Element, Node};
use rt_core::{Error, Length, Result};
use rt_document::{
    Block, CharProps, Comment, Field, FieldKind, Inline, ListId, ListRef, Mark, MarkKind, Note, NoteKind, OBJECT, Paragraph, Run, StyleId,
};
use std::sync::Arc;

const MAX_OPEN: usize = 1000;

/// What ties the start of a range to its end.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Key {
    Comment(String),
    Bookmark(String),
    Change(String),
}

/// A range begun and not ended; it covers the paragraphs in between.
#[derive(Clone)]
pub(super) struct Open {
    pub key: Key,
    pub kind: MarkKind,
    pub start: usize,
}

/// The paragraph being filled; a tracked deletion can finish several of them.
pub(super) struct Builder {
    pub current: Paragraph,
    pub done: Vec<Paragraph>,
    /// The last character was white space, so more of it collapses.
    space: bool,
}

/// Formatting in force at a point of the text.
#[derive(Clone, Default)]
pub(super) struct Format {
    pub style: Option<StyleId>,
    pub props: CharProps,
    pub size: Length,
}

impl Builder {
    pub fn text(&mut self, text: &str, format: &Format) {
        if text.is_empty() {
            return;
        }
        self.current.text.push_str(text);
        self.current.runs.push(Run { len: text.len(), style: format.style.clone(), props: format.props.clone() });
    }

    pub fn object(&mut self, inline: Inline, format: &Format) {
        self.text(OBJECT.encode_utf8(&mut [0; 4]), format);
        self.current.inlines.push(inline);
        self.space = false;
    }

    /// Character data of the file, with its white space collapsed.
    fn collapsed(&mut self, text: &str, format: &Format) {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            match c {
                ' ' | '\t' | '\r' | '\n' => {
                    if !self.space {
                        out.push(' ')
                    }
                    self.space = true;
                }
                c => {
                    out.push(if c == OBJECT { ' ' } else { c });
                    self.space = false;
                }
            }
        }
        self.text(&out, format)
    }

    fn literal(&mut self, text: &str, format: &Format) {
        self.text(text, format);
        self.space = false;
    }

    pub fn len(&self) -> usize {
        self.current.text.len()
    }
}

/// Puts the hidden object that stands for a wrapper at the start of the first paragraph from `start` on.
pub(super) fn prepend_marker(blocks: &mut [Arc<Block>], start: usize, shell: String) {
    let Some(at) = blocks.iter().skip(start).position(|b| b.as_paragraph().is_some()) else { return };
    let Some(Block::Paragraph(p)) = blocks.get_mut(start + at).map(Arc::make_mut) else { return };
    let size = OBJECT.len_utf8();
    p.text.insert(0, OBJECT);
    match p.runs.first_mut() {
        Some(run) => run.len += size,
        None => p.runs.push(Run { len: size, style: None, props: p.mark.clone() }),
    }
    for mark in &mut p.marks {
        if mark.range.start > 0 {
            mark.range.start += size
        }
        mark.range.end += size;
    }
    let xml = format!("<rt:wrapper rt:before=\"{at}\">{shell}</rt:wrapper>");
    p.inlines.insert(0, Inline::Unknown { format: "odf-wrapper".into(), xml, fallback: String::new() });
}

/// Ends the last paragraph with a page break, adding one after a table.
pub(super) fn append_break(blocks: &mut Vec<Arc<Block>>) {
    if blocks.last().is_some_and(|b| b.as_table().is_some()) {
        blocks.push(Arc::new(Block::Paragraph(Paragraph::default())))
    }
    let Some(Block::Paragraph(p)) = blocks.last_mut().map(Arc::make_mut) else { return };
    let size = OBJECT.len_utf8();
    p.text.push(OBJECT);
    p.runs.push(Run { len: size, style: None, props: p.mark.clone() });
    p.inlines.push(Inline::PageBreak);
    p.normalize();
}

impl Reader<'_> {
    /// `list` is the place in a list, or the indent of an unnumbered paragraph inside one.
    pub(super) fn paragraph_into(&mut self, e: &Element, list: Option<Result<ListRef, Option<Length>>>, sink: &mut Sink) -> Result<()> {
        let name = e.attr("text:style-name");
        let mut reference = self.para_ref(name);
        let style = reference.style.take().unwrap_or_else(StyleId::normal);
        let new_column = self.starts_column(name);
        self.apply_break(sink, reference.master.take(), new_column);
        let size = reference.char.size.unwrap_or_else(|| self.size_of(Some(&style)));
        let format = Format { style: None, props: reference.char.clone(), size };
        let mut p = Paragraph { style, props: std::mem::take(&mut reference.props), mark: format.props.clone(), ..Paragraph::default() };
        if let Some(marker) = e.attr("loext:marker-style-name") {
            let (_, props) = self.text_ref(marker, size);
            p.mark.apply(&props)
        }
        self.heading_level(e, &mut p);
        self.place_in_list(e, &mut p, list, reference.list_style.as_deref());
        let mut builder = Builder { current: p, done: Vec::new(), space: true };
        self.open.iter_mut().for_each(|o| o.start = 0);
        for object in std::mem::take(&mut self.pending) {
            self.inline(&object, &format, &mut builder)?;
        }
        if reference.column_before && !new_column {
            builder.object(Inline::ColumnBreak, &format);
            builder.space = true;
        }
        self.content(e, &format, &mut builder)?;
        if reference.page_after {
            builder.object(Inline::PageBreak, &format)
        }
        if reference.column_after {
            builder.object(Inline::ColumnBreak, &format)
        }
        self.finish(&mut builder)?;
        for paragraph in builder.done {
            sink.push(Block::Paragraph(paragraph));
        }
        Ok(())
    }

    /// Closes the current paragraph of `builder`; open ranges go on into the next one.
    pub(super) fn finish(&mut self, builder: &mut Builder) -> Result<()> {
        let end = builder.len();
        for open in &mut self.open {
            builder.current.marks.push(Mark { range: open.start.min(end)..end, kind: open.kind.clone() });
            open.start = 0;
        }
        self.marks = self.marks.saturating_add(builder.current.marks.len());
        if self.marks > super::MAX_MARKS {
            return Err(Error::TooLarge("too many marks".into()));
        }
        let mut done = std::mem::take(&mut builder.current);
        done.normalize();
        done.marks.sort_by_cached_key(|m| (m.range.start, m.range.end, format!("{:?}", m.kind)));
        builder.done.push(done);
        Ok(())
    }

    fn heading_level(&mut self, e: &Element, p: &mut Paragraph) {
        let chain = self.sheet.chain(&p.style);
        let inherited = chain.iter().find_map(|s| s.para.outline_level).or(self.sheet.default_para.outline_level).unwrap_or(0);
        let level = match e.name.as_str() {
            "text:h" => e.attr("text:outline-level").and_then(|v| v.parse::<u8>().ok()).unwrap_or(1).clamp(1, 9),
            _ => 0,
        };
        if level != inherited {
            p.props.outline_level = Some(level)
        }
    }

    fn place_in_list(&mut self, e: &Element, p: &mut Paragraph, list: Option<Result<ListRef, Option<Length>>>, own: Option<&str>) {
        let styled = self.sheet.chain(&p.style).iter().find_map(|s| s.list);
        let none = ListRef { list: ListId(0), level: 0, restart: None };
        match list {
            Some(Ok(reference)) if reference.list.0 != 0 => p.list = Some(reference),
            Some(Ok(_)) => {}
            Some(Err(indent)) => {
                p.list = styled.map(|_| none);
                p.props.indent_start = p.props.indent_start.or(indent);
            }
            None => match own {
                Some("") => p.list = Some(none),
                Some(name) => {
                    let list = self.list_id(name);
                    p.list = (list.0 != 0).then_some(ListRef { list, level: 0, restart: None })
                }
                None => {
                    // A heading numbered by the outline may start the count again.
                    let start = e.attr("text:start-value").and_then(|v| v.parse().ok());
                    if let (Some(start), Some(base)) = (start, styled) {
                        p.list = Some(ListRef { restart: Some(start), ..base })
                    }
                }
            },
        }
    }

    pub(super) fn content(&mut self, e: &Element, format: &Format, out: &mut Builder) -> Result<()> {
        for node in &e.children {
            match node {
                Node::Text(text) => out.collapsed(text, format),
                Node::Element(child) => self.inline(child, format, out)?,
            }
        }
        Ok(())
    }

    fn span(&mut self, name: Option<&str>, format: &Format) -> Format {
        let mut inner = format.clone();
        if let Some(name) = name {
            let (style, props) = self.text_ref(name, format.size);
            if let Some(style) = style {
                inner.style = Some(style)
            }
            inner.props.apply(&props);
            inner.size = inner.props.size.unwrap_or(inner.size);
        }
        inner
    }

    fn inline(&mut self, e: &Element, format: &Format, out: &mut Builder) -> Result<()> {
        match e.name.as_str() {
            "text:span" if e.attr("rt:date").is_some() || e.attr("rt:time").is_some() => {
                let kind = match e.attr("rt:date") {
                    Some(format) => FieldKind::Date { format: clip(format), fixed: true },
                    None => FieldKind::Time { format: clip(e.attr("rt:time").unwrap_or_default()), fixed: true },
                };
                out.object(Inline::Field(Field { kind, result: e.text() }), format)
            }
            "text:span" => {
                let inner = self.span(e.attr("text:style-name"), format);
                self.content(e, &inner, out)?
            }
            "text:a" => {
                let inner = self.span(e.attr("text:style-name"), format);
                let start = out.len();
                self.content(e, &inner, out)?;
                self.link(e, start, out)
            }
            "text:s" => {
                let count = e.attr("text:c").and_then(|c| c.parse().ok()).unwrap_or(1);
                self.repeat(count)?;
                out.literal(&" ".repeat(count), format)
            }
            "text:tab" => out.literal("\t", format),
            "text:line-break" => out.literal("\u{2028}", format),
            "text:bookmark" => self.point(out, MarkKind::Bookmark { name: clip(e.attr("text:name").unwrap_or_default()) }),
            "text:bookmark-start" | "text:reference-mark-start" => {
                let name = clip(e.attr("text:name").unwrap_or_default());
                let kind = MarkKind::Bookmark { name: name.clone() };
                if self.ends.contains(&name) || e.name == "text:reference-mark-start" {
                    self.open_range(Key::Bookmark(name), kind, out.len())?
                } else {
                    self.point(out, kind)
                }
            }
            "text:bookmark-end" | "text:reference-mark-end" => {
                self.close_range(&Key::Bookmark(clip(e.attr("text:name").unwrap_or_default())), out)
            }
            "text:reference-mark" => self.point(out, MarkKind::Bookmark { name: clip(e.attr("text:name").unwrap_or_default()) }),
            "office:annotation" => self.annotation(e, out)?,
            "office:annotation-end" => self.close_range(&Key::Comment(e.attr("office:name").unwrap_or_default().into()), out),
            "text:change-start" => {
                let id = e.attr("text:change-id").unwrap_or_default();
                if let Some(kind) = self.change_mark(id) {
                    self.open_range(Key::Change(id.into()), kind, out.len())?
                }
            }
            "text:change-end" => self.close_range(&Key::Change(e.attr("text:change-id").unwrap_or_default().into()), out),
            "text:change" => self.deletion(e.attr("text:change-id").unwrap_or_default(), out)?,
            "text:note" => self.note(e, format, out)?,
            "draw:a" => {
                let start = out.len();
                self.content(e, format, out)?;
                self.link(e, start, out)
            }
            "text:soft-page-break" | "text:number" => {}
            "text:meta" | "text:meta-field" => self.content(e, format, out)?,
            name if name.starts_with("draw:") => self.drawing_into(e, format, out)?,
            _ => match self.field(e) {
                Some(field) => out.object(Inline::Field(field), format),
                None => {
                    let unknown = self.unknown(e);
                    out.object(unknown, format)
                }
            },
        }
        Ok(())
    }

    fn link(&mut self, e: &Element, start: usize, out: &mut Builder) {
        let url = e.attr("xlink:href").unwrap_or_default().chars().take(4000).collect();
        let kind = MarkKind::Link { url, title: clip(e.attr("office:title").unwrap_or_default()) };
        if out.len() > start {
            out.current.marks.push(Mark { range: start..out.len(), kind })
        }
    }

    fn point(&mut self, out: &mut Builder, kind: MarkKind) {
        out.current.marks.push(Mark { range: out.len()..out.len(), kind })
    }

    pub(super) fn open_range(&mut self, key: Key, kind: MarkKind, start: usize) -> Result<()> {
        if self.open.len() >= MAX_OPEN {
            return Err(Error::TooLarge("too many ranges open at once".into()));
        }
        self.open.push(Open { key, kind, start });
        Ok(())
    }

    pub(super) fn close_range(&mut self, key: &Key, out: &mut Builder) {
        if let Some(at) = self.open.iter().rposition(|o| o.key == *key) {
            let open = self.open.remove(at);
            let end = out.len();
            out.current.marks.push(Mark { range: open.start.min(end)..end, kind: open.kind })
        }
    }

    /// Reads another flow of text (note, comment, frame) on its own.
    pub(super) fn story<'e>(&mut self, elements: impl Iterator<Item = &'e Element>) -> Result<Vec<Arc<Block>>> {
        let open = std::mem::take(&mut self.open);
        let pending = std::mem::take(&mut self.pending);
        let mut sink = Sink::plain();
        let mut result = elements.into_iter().try_for_each(|e| self.block(e, &mut sink));
        if result.is_ok() && !self.pending.is_empty() {
            result = self.paragraph_into(&Element::new("text:p"), None, &mut sink);
        }
        self.open = open;
        self.pending = pending;
        result?;
        Ok(sink.finish())
    }

    fn note(&mut self, e: &Element, format: &Format, out: &mut Builder) -> Result<()> {
        let kind = if e.attr("text:note-class") == Some("endnote") { NoteKind::Endnote } else { NoteKind::Footnote };
        let custom = e.child("text:note-citation").and_then(|c| c.attr("text:label")).map(clip);
        let blocks = self.story(e.child("text:note-body").into_iter().flat_map(Element::elements))?;
        let id = self.next_note(e);
        self.add_note(id, Note { kind, custom, blocks });
        out.object(Inline::Note(id), format);
        Ok(())
    }

    fn annotation(&mut self, e: &Element, out: &mut Builder) -> Result<()> {
        let text_of = |name: &str| e.child(name).map(Element::text).unwrap_or_default();
        let name = e.attr("office:name");
        let blocks = self.story(e.elements().filter(|c| matches!(c.name.as_str(), "text:p" | "text:list")))?;
        let initials = e.child("meta:creator-initials").or_else(|| e.child("loext:sender-initials"));
        let id = self.next_comment(name);
        let parent = e.attr("loext:parent-name").and_then(|n| self.comment_names.get(n)).copied();
        let comment = Comment {
            author: text_of("dc:creator"),
            initials: initials.map(Element::text).unwrap_or_default(),
            date: text_of("dc:date"),
            blocks,
            parent,
            resolved: e.attr("loext:resolved") == Some("true"),
        };
        self.add_comment(id, comment);
        match name {
            Some(name) if self.ends.contains(name) => {
                self.comment_names.insert(name.into(), id);
                self.open_range(Key::Comment(name.into()), MarkKind::Comment(id), out.len())?
            }
            _ => {
                if let Some(name) = name {
                    self.comment_names.insert(name.into(), id);
                }
                self.point(out, MarkKind::Comment(id))
            }
        }
        Ok(())
    }
}
