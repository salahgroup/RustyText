use crate::build::{self, MAX_BLOCKS, TableBuilder};
use crate::{html, text};
use pulldown_cmark::{Alignment as ColumnAlignment, Event, LinkType, Parser, Tag, TagEnd};
use rt_core::{Error, Length, Result};
use rt_document::{
    Alignment, Block, Border, BorderStyle, Borders, Cell, CharProps, Document, Inline, ListDef, ListId, ListRef, Marker, NoteId, NoteKind,
    Paragraph, StyleId, TableProps, Underline, UnderlineStyle, VerticalPosition,
};
use std::collections::HashMap;
use std::sync::Arc;

/// Reads a Markdown file.
pub fn read(bytes: &[u8]) -> Result<Document> {
    build::check_size(bytes)?;
    from_str(&text::decode(bytes).0)
}

/// Reads Markdown text. Only `data:` pictures are embedded.
pub fn from_str(source: &str) -> Result<Document> {
    build::check_size(source.as_bytes())?;
    let mut reader = Reader::default();
    for event in Parser::new_ext(source, super::options()) {
        reader.event(event)?;
        if reader.count > MAX_BLOCKS {
            return Err(Error::TooLarge("too many paragraphs".into()));
        }
    }
    Ok(reader.finish())
}

struct TableState {
    builder: TableBuilder,
    columns: Vec<ColumnAlignment>,
    column: usize,
}

#[derive(Default)]
struct Reader {
    doc: Document,
    blocks: Vec<Arc<Block>>,
    current: Option<Paragraph>,
    count: usize,
    /// Format flags, counted because they nest.
    bold: u32,
    italic: u32,
    strike: u32,
    underline: u32,
    superscript: u32,
    subscript: u32,
    quote: usize,
    heading: Option<u8>,
    code_block: Option<String>,
    html: Option<String>,
    metadata: Option<String>,
    /// Open links: start in the paragraph, address and title.
    links: Vec<(usize, String, String)>,
    /// Open picture: address and collected description.
    image: Option<(String, String)>,
    image_depth: u32,
    /// Open lists, and whether each level of the current one has its marker.
    lists: Vec<(ListId, Option<u64>)>,
    levels_set: Vec<bool>,
    item: Option<ListRef>,
    table: Option<TableState>,
    notes: HashMap<String, NoteId>,
    /// Body kept aside while a note definition is read.
    outside: Option<(NoteId, Vec<Arc<Block>>)>,
}

impl Reader {
    fn style(&self) -> StyleId {
        if let Some(level) = self.heading {
            StyleId::heading(level)
        } else if self.outside.is_some() {
            "FootnoteText".into()
        } else if self.quote > 0 {
            "Quote".into()
        } else if !self.lists.is_empty() {
            "ListParagraph".into()
        } else {
            StyleId::normal()
        }
    }

    fn open(&mut self) -> &mut Paragraph {
        let style = self.style();
        let level = self.lists.len().min(9);
        let (quote, item, count) = (self.quote, &mut self.item, &mut self.count);
        self.current.get_or_insert_with(|| {
            *count += 1;
            let mut p = Paragraph { style, list: item.take(), ..Paragraph::default() };
            if quote > 1 {
                p.props.indent_start = Some(Length::cm(1.5) * quote.min(8) as i64);
            } else if level > 0 && p.list.is_none() {
                // A further paragraph of an item lines up with its text.
                p.props.indent_start = Some(Length::cm(0.635) * (level as i64 + 1));
            }
            p
        })
    }

    fn flush(&mut self) {
        if let Some(p) = self.current.take() {
            self.blocks.push(build::paragraph_block(p));
        }
    }

    fn props(&self) -> CharProps {
        CharProps {
            bold: (self.bold > 0).then_some(true),
            italic: (self.italic > 0).then_some(true),
            strike: (self.strike > 0).then_some(true),
            underline: (self.underline > 0).then_some(Underline { style: UnderlineStyle::Single, color: None, words_only: false }),
            position: match (self.superscript > 0, self.subscript > 0) {
                (true, _) => Some(VerticalPosition::Superscript),
                (_, true) => Some(VerticalPosition::Subscript),
                _ => None,
            },
            ..CharProps::default()
        }
    }

    fn text(&mut self, content: &str, code: bool) {
        if let Some(block) = self.code_block.as_mut().or(self.metadata.as_mut()) {
            return block.push_str(content);
        }
        if let Some((_, description)) = self.image.as_mut() {
            return description.push_str(content);
        }
        let mut props = self.props();
        if code {
            props.font = Some("Liberation Mono".into());
        }
        let link = (!self.links.is_empty()).then(|| StyleId::from("Hyperlink"));
        build::push_text(self.open(), content, link.as_ref(), &props);
    }

    fn inline(&mut self, inline: Inline) {
        let props = self.props();
        build::push_inline(self.open(), inline, None, &props);
    }

    fn event(&mut self, event: Event<'_>) -> Result<()> {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag)?,
            Event::Text(t) => match self.html.as_mut() {
                Some(html) => html.push_str(&t),
                None => self.text(&t, false),
            },
            Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t) => self.text(&t, true),
            Event::Html(t) => match self.html.as_mut() {
                Some(html) => html.push_str(&t),
                None => self.tag_in_line(&t),
            },
            Event::InlineHtml(t) => self.tag_in_line(&t),
            Event::SoftBreak => self.text(" ", false),
            Event::HardBreak => self.text("\n", false),
            Event::Rule => self.rule(),
            Event::TaskListMarker(done) => self.text(if done { "☒ " } else { "☐ " }, false),
            Event::FootnoteReference(label) => {
                if self.outside.is_none() {
                    let id = self.note(&label);
                    let style = StyleId::from("FootnoteReference");
                    build::push_inline(self.open(), Inline::Note(id), Some(&style), &CharProps::default());
                } else {
                    self.text(&format!("[^{label}]"), false);
                }
            }
        }
        Ok(())
    }

    fn note(&mut self, label: &str) -> NoteId {
        let doc = &mut self.doc;
        *self.notes.entry(label.to_owned()).or_insert_with(|| build::add_note(doc, NoteKind::Footnote, Vec::new()))
    }

    /// The few HTML tags that Markdown writers use for what Markdown lacks.
    fn tag_in_line(&mut self, tag: &str) {
        let tag = tag.trim().to_ascii_lowercase();
        match tag.as_str() {
            "<br>" | "<br/>" | "<br />" => self.text("\n", false),
            "<u>" | "<ins>" => self.underline += 1,
            "</u>" | "</ins>" => self.underline = self.underline.saturating_sub(1),
            "<sup>" => self.superscript += 1,
            "</sup>" => self.superscript = self.superscript.saturating_sub(1),
            "<sub>" => self.subscript += 1,
            "</sub>" => self.subscript = self.subscript.saturating_sub(1),
            "<b>" | "<strong>" => self.bold += 1,
            "</b>" | "</strong>" => self.bold = self.bold.saturating_sub(1),
            "<i>" | "<em>" => self.italic += 1,
            "</i>" | "</em>" => self.italic = self.italic.saturating_sub(1),
            "<s>" | "<del>" => self.strike += 1,
            "</s>" | "</del>" => self.strike = self.strike.saturating_sub(1),
            "<!-- pagebreak -->" => self.inline(Inline::PageBreak),
            _ => {}
        }
    }

    fn rule(&mut self) {
        self.flush();
        let line = Border { style: BorderStyle::Single, width: Length::pt(0.75), color: None, padding: Length::ZERO };
        self.open().props.borders = Some(Borders { bottom: Some(line), ..Borders::default() });
        self.flush();
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => self.flush(),
            Tag::Heading { level, .. } => {
                self.flush();
                self.heading = Some(level as u8);
                self.open();
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote += 1;
            }
            Tag::CodeBlock(_) => {
                self.flush();
                self.code_block = Some(String::new());
            }
            Tag::List(start) => self.start_list(start),
            Tag::Item => {
                self.flush();
                let level = self.lists.len().saturating_sub(1).min(8) as u8;
                self.item = self.lists.last().map(|&(list, _)| ListRef { list, level, restart: None });
            }
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Superscript => self.superscript += 1,
            Tag::Subscript => self.subscript += 1,
            Tag::Link { link_type, dest_url, title, .. } => {
                let at = self.open().text.len();
                let prefix = if link_type == LinkType::Email { "mailto:" } else { "" };
                self.links.push((at, format!("{prefix}{dest_url}"), title.to_string()));
            }
            Tag::Image { dest_url, .. } => {
                self.image_depth += 1;
                self.image.get_or_insert_with(|| (dest_url.to_string(), String::new()));
            }
            Tag::HtmlBlock => {
                self.flush();
                self.html = Some(String::new());
            }
            Tag::MetadataBlock(_) => self.metadata = Some(String::new()),
            Tag::Table(columns) => {
                self.flush();
                self.table = Some(TableState { builder: TableBuilder::default(), columns, column: 0 });
            }
            Tag::TableHead => self.start_row(true),
            Tag::TableRow => self.start_row(false),
            Tag::TableCell => self.flush(),
            Tag::FootnoteDefinition(label) => {
                self.flush();
                let id = self.note(&label);
                if self.outside.is_none() {
                    self.outside = Some((id, std::mem::take(&mut self.blocks)));
                }
            }
            _ => {}
        }
    }

    fn start_row(&mut self, header: bool) {
        if let Some(table) = self.table.as_mut() {
            table.builder.start_row(header);
            table.column = 0;
        }
    }

    fn end(&mut self, tag: TagEnd) -> Result<()> {
        match tag {
            TagEnd::Paragraph | TagEnd::Item => {
                if self.item.is_some() {
                    self.open();
                }
                self.flush();
            }
            TagEnd::Heading(_) => {
                self.flush();
                self.heading = None;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote = self.quote.saturating_sub(1);
            }
            TagEnd::CodeBlock => self.end_code(),
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Superscript => self.superscript = self.superscript.saturating_sub(1),
            TagEnd::Subscript => self.subscript = self.subscript.saturating_sub(1),
            TagEnd::Link => {
                if let (Some((start, url, title)), Some(p)) = (self.links.pop(), self.current.as_mut())
                    && let Some(url) = html::safe_url(&url)
                {
                    build::add_link(p, start, url, &title);
                }
            }
            TagEnd::Image => self.end_image(),
            TagEnd::HtmlBlock => self.end_html()?,
            TagEnd::MetadataBlock(_) => self.end_metadata(),
            TagEnd::TableCell => self.end_cell(),
            TagEnd::Table => self.end_table(),
            TagEnd::FootnoteDefinition => self.end_note(),
            _ => {}
        }
        Ok(())
    }

    fn start_list(&mut self, start: Option<u64>) {
        self.flush();
        let level = self.lists.len().min(8);
        let kind_differs = |doc: &Document, id| {
            let marker = doc.lists.get(&id).and_then(|d: &ListDef| d.levels.get(level)).map(|l| &l.marker);
            matches!(marker, Some(Marker::Number { .. })) != start.is_some()
        };
        let reused =
            self.lists.last().map(|l| l.0).filter(|&id| !(self.levels_set.get(level) == Some(&true) && kind_differs(&self.doc, id)));
        let id = reused.unwrap_or_else(|| {
            self.levels_set = vec![false; 9];
            build::add_list(&mut self.doc, ListDef::bullets())
        });
        if let Some(set) = self.levels_set.get_mut(level).filter(|s| !**s) {
            *set = true;
            let numbers = ListDef::numbers();
            let bullets = ListDef::bullets();
            let from = if start.is_some() { numbers } else { bullets };
            build::set_level(&mut self.doc, id, level as u8, |l| {
                if let Some(spec) = from.levels.get(level) {
                    l.marker = spec.marker.clone();
                }
                l.start = start.and_then(|s| u32::try_from(s).ok()).unwrap_or(1);
            });
        }
        self.lists.push((id, start));
    }

    fn end_code(&mut self) {
        let Some(code) = self.code_block.take() else { return };
        for line in code.strip_suffix('\n').unwrap_or(&code).split('\n') {
            self.open().style = "Code".into();
            if let Some(p) = self.current.as_mut() {
                build::push_text(p, line, None, &CharProps::default());
            }
            self.flush();
        }
    }

    fn end_image(&mut self) {
        self.image_depth = self.image_depth.saturating_sub(1);
        if self.image_depth > 0 {
            return;
        }
        let Some((url, description)) = self.image.take() else { return };
        match html::data_url(&url).and_then(|bytes| build::add_image(&mut self.doc, bytes)) {
            Some((media, size)) => {
                let limit = Length::cm(16.0);
                let factor = (limit.0 as f64 / size.width.0.max(1) as f64).min(1.0);
                let size = rt_core::Size::new(size.width.scale(factor), size.height.scale(factor));
                self.inline(build::image_inline(media, size, &description));
            }
            None => self.text(&description, false),
        }
    }

    fn end_html(&mut self) -> Result<()> {
        let Some(source) = self.html.take() else { return Ok(()) };
        if source.trim() == "<!-- pagebreak -->" {
            self.inline(Inline::PageBreak);
            self.flush();
            return Ok(());
        }
        let (doc, blocks) = html::read_into(&source, std::mem::take(&mut self.doc))?;
        self.doc = doc;
        self.count += blocks.len();
        self.blocks.extend(blocks);
        Ok(())
    }

    /// Reads the simple `name: value` lines of a YAML header.
    fn end_metadata(&mut self) {
        for line in self.metadata.take().unwrap_or_default().lines() {
            let Some((name, value)) = line.split_once(':') else { continue };
            let value = value.trim().trim_matches(['"', '\'']).to_owned();
            match name {
                "title" => self.doc.meta.title = value,
                "author" => self.doc.meta.author = value,
                "subject" => self.doc.meta.subject = value,
                "description" => self.doc.meta.description = value,
                _ => {}
            }
        }
    }

    fn end_cell(&mut self) {
        self.open();
        if let Some(table) = self.table.as_mut() {
            let alignment = match table.columns.get(table.column) {
                Some(ColumnAlignment::Center) => Some(Alignment::Center),
                Some(ColumnAlignment::Right) => Some(Alignment::End),
                _ => None,
            };
            if let Some(mut p) = self.current.take() {
                p.style = StyleId::normal();
                p.props.alignment = alignment;
                table.builder.push(Cell { blocks: vec![build::paragraph_block(p)], ..Cell::default() }, 1, 1);
            }
            table.column += 1;
        }
    }

    fn end_table(&mut self) {
        let Some(state) = self.table.take() else { return };
        let line = Some(Border { style: BorderStyle::Single, width: Length::pt(0.5), color: None, padding: Length::ZERO });
        let borders = Borders { top: line, end: line, bottom: line, start: line, inside_horizontal: line, inside_vertical: line };
        let props = TableProps { borders, ..TableProps::default() };
        let width = self.doc.sections.last().map_or(Length::cm(16.0), |s| s.page.text_width());
        if let Some(table) = state.builder.finish(&[], width, props) {
            self.blocks.push(Arc::new(Block::Table(table)));
        }
    }

    fn end_note(&mut self) {
        self.flush();
        let Some((id, body)) = self.outside.take() else { return };
        let blocks = std::mem::replace(&mut self.blocks, body);
        if let Some(note) = self.doc.notes.get_mut(&id) {
            Arc::make_mut(note).blocks = build::close_blocks(blocks);
        }
    }

    fn finish(mut self) -> Document {
        self.flush();
        build::set_body(&mut self.doc, self.blocks);
        self.doc
    }
}
