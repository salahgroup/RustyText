//! Walks the parsed page and fills a document.

use super::css::{self, Look, Sheet};
use crate::build::{self, MAX_BLOCKS};
use rt_core::{Color, Error, Language, Length, Result};
use rt_document::{
    Block, CharProps, Document, Field, FieldKind, Inline, ListId, ListRef, Mark, MarkKind, ParaProps, Paragraph, StyleId, Underline,
    UnderlineStyle, VerticalPosition,
};
use scraper::{ElementRef, Html, Node};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Deepest element walked; what is below only gives its text.
const MAX_DEPTH: usize = 200;

/// What inline content inherits.
#[derive(Clone, Default)]
pub(super) struct Context {
    pub look: Look,
    pub link: Option<(String, String)>,
    pub style: Option<StyleId>,
}

/// What a new paragraph starts with.
#[derive(Clone)]
pub(super) struct Template {
    pub style: StyleId,
    pub props: ParaProps,
    pub list: Option<ListRef>,
}

impl Default for Template {
    fn default() -> Self {
        Self { style: StyleId::normal(), props: ParaProps::default(), list: None }
    }
}

pub(super) struct Reader<'a> {
    pub doc: Document,
    pub sheet: Sheet,
    /// Blocks of the container being filled: body, cell or note.
    pub blocks: Vec<Arc<Block>>,
    pub current: Option<Paragraph>,
    pub template: Template,
    /// Paragraphs and cells made so far.
    pub count: usize,
    /// Collapsed white space waiting for a following character.
    space: Option<Context>,
    pub bookmarks: Vec<String>,
    /// Identifiers that links of the page point to.
    pub targets: HashSet<String>,
    pub notes: HashMap<String, ElementRef<'a>>,
    pub in_note: bool,
    pub lists: Vec<ListId>,
    /// Lists made from Word's `mso-list` numbers.
    pub word_lists: HashMap<u32, ListId>,
    pub table_depth: usize,
    /// Width available to a table at this place.
    pub width: Length,
}

pub(super) fn parse(html: &str) -> Result<Document> {
    let (mut doc, blocks) = parse_into(html, Document::new())?;
    build::set_body(&mut doc, blocks);
    Ok(doc)
}

/// Adds the page's lists, notes and pictures to `doc` and returns its blocks.
pub(super) fn parse_into(html: &str, doc: Document) -> Result<(Document, Vec<Arc<Block>>)> {
    super::check_nesting(html)?;
    let page = Html::parse_document(html);
    let mut reader = Reader {
        doc,
        sheet: Sheet::default(),
        blocks: Vec::new(),
        current: None,
        template: Template::default(),
        count: 0,
        space: None,
        bookmarks: Vec::new(),
        targets: HashSet::new(),
        notes: HashMap::new(),
        in_note: false,
        lists: Vec::new(),
        word_lists: HashMap::new(),
        table_depth: 0,
        width: rt_document::PageSetup::default().text_width(),
    };
    let root = page.root_element();
    reader.survey(root);
    reader.element(root, &Context::default(), 0);
    reader.flush();
    if reader.count > MAX_BLOCKS {
        return Err(Error::TooLarge("too many paragraphs".into()));
    }
    Ok((reader.doc, reader.blocks))
}

/// Inline formatting that a tag means by itself.
fn tag_look(element: &ElementRef<'_>, look: &mut Look, parent: Length) {
    let underline = Underline { style: UnderlineStyle::Single, color: None, words_only: false };
    let chr = &mut look.chr;
    match element.value().name() {
        "b" | "strong" | "th" => chr.bold = Some(true),
        "i" | "em" | "cite" | "dfn" | "var" | "address" => chr.italic = Some(true),
        "u" | "ins" => chr.underline = Some(underline),
        "s" | "strike" | "del" => chr.strike = Some(true),
        "sup" => chr.position = Some(VerticalPosition::Superscript),
        "sub" => chr.position = Some(VerticalPosition::Subscript),
        "code" | "kbd" | "samp" | "tt" => chr.font = Some("Liberation Mono".into()),
        "mark" => chr.highlight = Some(Some(Color::rgb(255, 255, 0))),
        "small" => chr.size = Some(parent.scale(0.85)),
        "big" => chr.size = Some(parent.scale(1.2)),
        "center" => look.para.alignment = Some(rt_document::Alignment::Center),
        "font" => {
            if let Some(face) = element.attr("face") {
                css::apply(look, "font-family", face, parent);
            }
            if let Some(color) = element.attr("color") {
                css::apply(look, "color", color, parent);
            }
            let size = element.attr("size").and_then(|s| s.trim().parse::<i32>().ok());
            if let Some(size) = size.filter(|s| (1..=7).contains(s)) {
                let points = [7.5, 10.0, 12.0, 13.5, 18.0, 24.0, 36.0];
                look.chr.size = points.get(size as usize - 1).map(|&p| Length::pt(p));
            }
        }
        _ => {}
    }
}

impl<'a> Reader<'a> {
    /// The cascade for one element: tag, style sheets, presentation attributes, `style`.
    pub(super) fn look(&self, element: ElementRef<'_>, parent: &Look) -> Look {
        let mut look = parent.child();
        let size = parent.chr.size.unwrap_or(Length::pt(11.0));
        tag_look(&element, &mut look, size);
        for body in self.sheet.matching(&element) {
            for (name, value) in css::declarations(body) {
                css::apply(&mut look, &name, value, size);
            }
        }
        for (attribute, property) in [("align", "text-align"), ("dir", "direction"), ("bgcolor", "background-color")] {
            if let Some(value) = element.attr(attribute) {
                css::apply(&mut look, property, value, size);
            }
        }
        if let Some(lang) = element.attr("lang").filter(|l| (2..=16).contains(&l.len()) && l.is_ascii()) {
            look.chr.language = Some(Language(lang.to_owned()));
        }
        for (name, value) in element.attr("style").into_iter().flat_map(css::declarations) {
            css::apply(&mut look, &name, value, size);
        }
        look.hidden |= element.attr("hidden").is_some();
        look
    }

    pub(super) fn children(&mut self, element: ElementRef<'a>, context: &Context, depth: usize) {
        for child in element.children() {
            match child.value() {
                Node::Text(text) => self.text(text, context),
                Node::Element(_) => {
                    if let Some(child) = ElementRef::wrap(child) {
                        self.element(child, context, depth + 1)
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn element(&mut self, element: ElementRef<'a>, context: &Context, depth: usize) {
        if self.count > MAX_BLOCKS {
            return;
        }
        let name = element.value().name();
        match name {
            "head" | "script" | "style" | "title" | "template" | "noscript" | "iframe" | "object" | "svg" | "select" | "textarea" => return,
            "br" => return self.line_break(element, context),
            "img" => return self.image(element, context),
            "input" if element.attr("type") == Some("checkbox") => {
                return self.text(if element.attr("checked").is_some() { "☒" } else { "☐" }, context);
            }
            _ => {}
        }
        if depth > MAX_DEPTH {
            let text: String = element.text().collect();
            return self.text(&text, context);
        }
        let mut inner = Context { look: self.look(element, &context.look), ..context.clone() };
        if inner.look.hidden && !element.value().classes().any(|c| c == "rt-hidden") {
            return;
        }
        if inner.look.list_ignore || self.note_content_skipped(element) {
            return;
        }
        if element.value().classes().any(|c| c == "rt-hidden") {
            inner.look.chr.hidden = Some(true);
        }
        self.bookmark(element);
        if let Some(tabs) = element.attr("style").and_then(|s| css::declarations(s).find(|d| d.0 == "mso-tab-count")) {
            let tabs = tabs.1.parse().unwrap_or(1).clamp(1, 32);
            return self.push_text(&"\t".repeat(tabs), &inner);
        }
        match name {
            "div" if matches!(element.attr("title"), Some("header" | "footer")) && !self.in_note => {
                self.page_part(element, element.attr("title") == Some("footer"), context, depth)
            }
            "sdfield" if element.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("page")) => {
                let field = Field { kind: FieldKind::PageNumber { format: None, offset: 0 }, result: element.text().collect() };
                self.push_inline(Inline::Field(field), &inner)
            }
            "a" => self.anchor(element, inner, depth),
            "table" => self.table(element, &inner, depth),
            "ul" | "ol" | "menu" => self.list(element, &inner, depth),
            "li" => self.item(element, &inner, depth),
            "hr" => self.rule(&inner),
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" => self.paragraph_element(element, inner, context, depth),
            "div" | "body" | "section" | "article" | "header" | "footer" | "nav" | "aside" | "main" | "figure" | "figcaption" | "dl"
            | "dt" | "dd" | "address" | "center" | "caption" | "blockquote" | "form" | "fieldset" => {
                self.container(element, inner, context, depth)
            }
            _ => self.children(element, &inner, depth),
        }
    }

    /// A block that may hold other blocks.
    fn container(&mut self, element: ElementRef<'a>, mut inner: Context, context: &Context, depth: usize) {
        if element.attr("style").is_some_and(|s| s.contains("footnote-list") || s.contains("endnote-list")) {
            return;
        }
        self.flush();
        let saved = self.template.clone();
        match element.value().name() {
            "blockquote" => self.template.style = "Quote".into(),
            "caption" | "figcaption" => self.template.style = "Caption".into(),
            "body" => {}
            _ => {}
        }
        self.set_block_look(element, &mut inner, context);
        self.children(element, &inner, depth);
        self.flush();
        self.template = saved;
    }

    /// Moves the box properties of a block element to the paragraphs it will hold.
    fn set_block_look(&mut self, element: ElementRef<'_>, inner: &mut Context, context: &Context) {
        if element.value().name() != "body" {
            self.template.props.apply(&inner.look.para);
            if let Some(shading) = css::shading(&inner.look) {
                self.template.props.shading = Some(shading);
            }
        }
        inner.look.chr.highlight = context.look.chr.highlight;
        if let Some(style) = element.attr("data-rt-style").filter(|s| self.doc.styles.styles.contains_key(&StyleId::from(*s))) {
            self.template.style = style.into();
        }
    }

    /// `p`, headings and `pre`: a paragraph even when empty.
    fn paragraph_element(&mut self, element: ElementRef<'a>, mut inner: Context, context: &Context, depth: usize) {
        self.flush();
        let saved = self.template.clone();
        let name = element.value().name();
        match name.strip_prefix('h').and_then(|l| l.parse::<u8>().ok()) {
            Some(level) => self.template.style = StyleId::heading(level),
            None if name == "pre" => {
                self.template.style = "Code".into();
                inner.look.preformatted = true;
            }
            None => {
                if let Some(style) = element.value().classes().find_map(word_style) {
                    self.template.style = style.into()
                }
            }
        }
        self.set_block_look(element, &mut inner, context);
        if let Some((number, level)) = inner.look.list {
            self.word_list(element, number, level);
        }
        let before = self.count;
        self.children(element, &inner, depth);
        if self.count == before {
            self.open(&inner);
        }
        self.flush();
        self.template = saved;
    }

    /// Starts a paragraph from the template if none is open.
    pub(super) fn open(&mut self, context: &Context) -> &mut Paragraph {
        let (template, bookmarks) = (&mut self.template, &mut self.bookmarks);
        let count = &mut self.count;
        let doc = &self.doc;
        self.current.get_or_insert_with(|| {
            *count += 1;
            let mut p = Paragraph { style: template.style.clone(), list: template.list.take(), ..Paragraph::default() };
            p.props = trim_para(doc, &p, &template.props);
            p.mark = trim_char(doc, &p.style, &context.look.chr);
            p.marks.extend(bookmarks.drain(..).map(|name| Mark { range: 0..0, kind: MarkKind::Bookmark { name } }));
            p
        })
    }

    pub(super) fn flush(&mut self) {
        self.space = None;
        let Some(mut p) = self.current.take() else { return };
        if p.text.ends_with('\u{2028}') {
            build::pop_char(&mut p);
        }
        if p.text.chars().all(|c| c == '\u{a0}') {
            p.text.clear();
            p.normalize();
        }
        self.blocks.push(build::paragraph_block(p));
    }

    pub(super) fn push_inline(&mut self, inline: Inline, context: &Context) {
        self.put_space();
        let p = self.open(context);
        let (start, style) = (p.text.len(), p.style.clone());
        let chr = trim_char(&self.doc, &style, &context.look.chr);
        let Some(p) = self.current.as_mut() else { return };
        build::push_inline(p, inline, context.style.as_ref(), &chr);
        if let Some((url, title)) = &context.link {
            build::add_link(p, start, url, title);
        }
    }

    /// Appends text as it is, without collapsing white space.
    pub(super) fn push_text(&mut self, text: &str, context: &Context) {
        if text.is_empty() {
            return;
        }
        let style = self.open(context).style.clone();
        let chr = trim_char(&self.doc, &style, &context.look.chr);
        let Some(p) = self.current.as_mut() else { return };
        let start = p.text.len();
        build::push_text(p, text, context.style.as_ref(), &chr);
        if let Some((url, title)) = &context.link {
            build::add_link(p, start, url, title);
        }
    }

    fn put_space(&mut self) {
        if let Some(context) = self.space.take() {
            self.push_text(" ", &context);
        }
    }

    pub(super) fn text(&mut self, text: &str, context: &Context) {
        if context.look.preformatted {
            return self.preformatted(text, context);
        }
        let mut word = String::new();
        for c in text.chars() {
            if matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{c}') {
                self.word(&mut word, context);
                let open = self.current.as_ref().is_some_and(|p| !p.text.is_empty() && !p.text.ends_with(['\u{2028}', ' ', '\t']));
                if open && self.space.is_none() {
                    self.space = Some(context.clone());
                }
            } else {
                word.push(c);
            }
        }
        self.word(&mut word, context);
    }

    fn word(&mut self, word: &mut String, context: &Context) {
        if !word.is_empty() {
            self.put_space();
            self.push_text(word, context);
            word.clear();
        }
    }

    /// Spaces are kept; a new line breaks the paragraph in `pre`, else the line.
    fn preformatted(&mut self, text: &str, context: &Context) {
        self.put_space();
        let text = text.replace("\r\n", "\n");
        if self.template.style.0 != "Code" {
            return self.push_text(&text, context);
        }
        for (i, line) in text.strip_suffix('\n').unwrap_or(&text).split('\n').enumerate() {
            if i > 0 {
                self.open(context);
                self.flush();
            }
            self.push_text(line, context);
        }
        if text.ends_with('\n') {
            self.open(context);
            self.flush();
        }
    }

    fn line_break(&mut self, element: ElementRef<'_>, context: &Context) {
        if element.value().classes().any(|c| c == "Apple-interchange-newline") {
            return;
        }
        let look = self.look(element, &context.look);
        self.space = None;
        let style = element.attr("style").unwrap_or_default();
        if look.para.page_break_before == Some(true) {
            let kind = if style.contains("column") { Inline::ColumnBreak } else { Inline::PageBreak };
            return self.push_inline(kind, context);
        }
        if style.contains("break-before:column") || style.contains("break-before: column") {
            return self.push_inline(Inline::ColumnBreak, context);
        }
        self.push_text("\u{2028}", context);
    }

    /// An empty paragraph with a line under it.
    fn rule(&mut self, context: &Context) {
        self.flush();
        let line =
            rt_document::Border { style: rt_document::BorderStyle::Single, width: Length::pt(0.75), color: None, padding: Length::ZERO };
        let saved = self.template.clone();
        self.template.props.borders = Some(rt_document::Borders { bottom: Some(line), ..Default::default() });
        self.open(context);
        self.flush();
        self.template = saved;
    }
}

/// Built-in style of a class that Word or LibreOffice give their paragraphs.
fn word_style(class: &str) -> Option<&'static str> {
    Some(match class {
        "MsoTitle" => "Title",
        "MsoSubtitle" => "Subtitle",
        "MsoQuote" => "Quote",
        "MsoCaption" => "Caption",
        _ => return None,
    })
}

/// Drops what only repeats the style: pasted HTML spells out black, normal weight and the like everywhere.
pub(super) fn trim_char(doc: &Document, style: &StyleId, chr: &CharProps) -> CharProps {
    let probe = Paragraph { style: style.clone(), ..Paragraph::default() };
    let base = doc.mark_format(&probe);
    let mut out = chr.clone();
    let same = |value: Option<bool>, base: bool| value.filter(|&v| v != base);
    out.bold = same(out.bold, base.bold);
    out.italic = same(out.italic, base.italic);
    out.strike = same(out.strike, base.strike);
    out.small_caps = same(out.small_caps, base.small_caps);
    out.all_caps = same(out.all_caps, base.all_caps);
    out.color = out.color.filter(|&c| c != base.color && !(base.color.is_none() && c == Some(Color::BLACK)));
    out.highlight = out.highlight.filter(|&c| c.is_some() && c != Some(Color::WHITE));
    out.underline = out.underline.filter(|u| u.style != base.underline.style);
    out.position = out.position.filter(|&p| p != base.position);
    out.spacing = out.spacing.filter(|&s| s != base.spacing);
    out.font = out.font.filter(|f| *f != base.font);
    out.size = out.size.filter(|&s| s != base.size);
    out.language = out.language.filter(|l| *l != base.language);
    out
}

fn trim_para(doc: &Document, p: &Paragraph, props: &ParaProps) -> ParaProps {
    let base = doc.para_format(&Paragraph { style: p.style.clone(), list: p.list, ..Paragraph::default() });
    let mut out = props.clone();
    out.alignment = out.alignment.filter(|&v| v != base.alignment);
    out.indent_start = out.indent_start.filter(|&v| v != base.indent_start);
    out.indent_end = out.indent_end.filter(|&v| v != base.indent_end);
    out.indent_first = out.indent_first.filter(|&v| v != base.indent_first);
    out.space_before = out.space_before.filter(|&v| v != base.space_before);
    out.space_after = out.space_after.filter(|&v| v != base.space_after);
    out.line_spacing = out.line_spacing.filter(|&v| v != base.line_spacing);
    out.page_break_before = out.page_break_before.filter(|&v| v != base.page_break_before);
    out.right_to_left = out.right_to_left.filter(|&v| v != base.right_to_left);
    out
}
