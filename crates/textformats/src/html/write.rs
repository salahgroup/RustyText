//! Writes a document as a page, or as a fragment for the clipboard.

mod blocks;

use super::objects::safe_url;
use super::style_out as css;
use crate::walk::{self, Numbering, Piece, Segment};
use base64::Engine;
use rt_core::Result;
use rt_document::{
    Block, Document, Drawing, DrawingKind, Inline, MarkKind, NoteId, NoteKind, Paragraph, Run, StyleId, StyleKind, VerticalPosition,
};
use std::collections::BTreeSet;
use std::fmt::Write;
use std::sync::Arc;

/// Writes a complete UTF-8 page.
pub fn write(doc: &Document) -> Result<Vec<u8>> {
    let (styles, body) = render(doc, true);
    let meta = &doc.meta;
    let mut head =
        format!("<meta charset=\"utf-8\">\n<meta name=\"generator\" content=\"RustyText\">\n<title>{}</title>\n", escape(&meta.title));
    for (name, value) in
        [("author", &meta.author), ("subject", &meta.subject), ("description", &meta.description), ("keywords", &meta.keywords.join(", "))]
    {
        if !value.is_empty() {
            let _ = writeln!(head, "<meta name=\"{name}\" content=\"{}\">", escape(value));
        }
    }
    let lang = escape(&doc.settings.language.0);
    Ok(format!(
        "<!DOCTYPE html>\n<html lang=\"{lang}\">\n<head>\n{head}{styles}</head>\n<body class=\"rt-page\">\n{body}</body>\n</html>\n"
    )
    .into_bytes())
}

/// Writes the style rules and the content, without the page around them.
pub fn write_fragment(doc: &Document) -> Result<String> {
    let (styles, body) = render(doc, false);
    Ok(format!("{styles}{body}"))
}

pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '\u{ad}' => out.push_str("&shy;"),
            '\u{2028}' => out.push_str("<br>"),
            c if c.is_control() && c != '\t' && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

/// A style id as a CSS class.
fn class_of(style: &StyleId) -> String {
    style.0.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

struct Writer<'a> {
    doc: &'a Document,
    out: String,
    used: BTreeSet<StyleId>,
    notes: Vec<NoteId>,
    /// A new document: the styles a reader of the page starts from.
    reference: Document,
    numbering: Numbering,
    /// Content of text frames met in the current paragraph.
    frames: Vec<&'a [Arc<Block>]>,
}

fn render(doc: &Document, whole_page: bool) -> (String, String) {
    let mut w = Writer {
        doc,
        out: String::new(),
        used: BTreeSet::new(),
        notes: Vec::new(),
        reference: Document::new(),
        numbering: Numbering::default(),
        frames: Vec::new(),
    };
    let blocks: Vec<&Arc<Block>> = walk::body(doc).collect();
    let page = doc.sections.first().map(|s| &s.page).filter(|_| whole_page);
    w.page_part("header", page.and_then(|p| p.header.default.as_ref()));
    w.blocks(&blocks, 0);
    w.page_part("footer", page.and_then(|p| p.footer.default.as_ref()));
    w.notes_section();
    (w.style_sheet(), w.out)
}

impl<'a> Writer<'a> {
    fn style_sheet(&self) -> String {
        let chars = &self.doc.styles.default_char;
        let mut out = String::from("<style>\n");
        let empty = Paragraph::default();
        let base = self.doc.mark_format(&empty);
        if chars.font.is_some() || chars.size.is_some() {
            let _ = writeln!(out, "body.rt-page {{ font-family: '{}'; font-size: {} }}", escape(&base.font), css::points(base.size));
        }
        out.push_str("table { border-collapse: collapse }\ntd { vertical-align: top; padding: 0 5pt }\n");
        for id in &self.used {
            let probe = Paragraph { style: id.clone(), ..Paragraph::default() };
            let format = self.doc.mark_format(&probe);
            let mut rules = css::paragraph(&self.doc.para_format(&probe), None);
            rules.push(format!("font-family:'{}'", escape(&format.font)));
            rules.push(format!("font-size:{}", css::points(format.size)));
            rules.push(format!("font-weight:{}", if format.bold { "bold" } else { "normal" }));
            rules.push(format!("font-style:{}", if format.italic { "italic" } else { "normal" }));
            if let Some(color) = format.color {
                rules.push(format!("color:{}", css::hex(color)));
            }
            let _ = writeln!(out, ".rt-{} {{ {} }}", class_of(id), rules.join("; "));
        }
        out.push_str("</style>\n");
        out
    }

    /// The style a reader will give a paragraph of style `id`.
    fn known(&self, id: &StyleId) -> StyleId {
        if self.reference.styles.styles.contains_key(id) { id.clone() } else { StyleId::normal() }
    }

    /// Opening tag attributes of a paragraph: style class and direct formatting.
    fn attributes(&mut self, p: &Paragraph, default_style: &str) -> String {
        let mut out = String::new();
        self.used.insert(p.style.clone());
        let _ = write!(out, " class=\"rt-{}\"", class_of(&p.style));
        if p.style.0 != default_style && self.doc.styles.styles.get(&p.style).is_some_and(|s| s.kind == StyleKind::Paragraph) {
            let _ = write!(out, " data-rt-style=\"{}\"", escape(&p.style.0));
        }
        let probe = |style| Paragraph { style, list: p.list, ..Paragraph::default() };
        let format = self.doc.para_format(p);
        // What differs from either sheet is spelled out: ours for this reader, the document's for the others.
        let mut rules = css::paragraph(&format, Some(&self.doc.para_format(&probe(p.style.clone()))));
        let ours = css::paragraph(&format, Some(&self.reference.para_format(&probe(self.known(&p.style)))));
        rules.extend(ours.into_iter().filter(|r| !rules.contains(r)).collect::<Vec<_>>());
        let text = &p.text;
        if text.contains("  ") || text.contains('\t') || text.starts_with(' ') || text.ends_with(' ') {
            rules.push("white-space:pre-wrap".into());
        }
        if !rules.is_empty() {
            let _ = write!(out, " style=\"{}\"", rules.join(";"));
        }
        out
    }

    /// The paragraph's content, without the element around it.
    fn content(&mut self, p: &'a Paragraph) {
        let mut points: Vec<(usize, &str)> = p
            .marks
            .iter()
            .filter_map(|m| match &m.kind {
                MarkKind::Bookmark { name } => Some((m.range.start, name.as_str())),
                _ => None,
            })
            .collect();
        points.sort_unstable();
        let mut points = points.into_iter().peekable();
        let mut link = None;
        for segment in walk::segments(p) {
            if segment.deleted() {
                continue;
            }
            let target = segment.link.filter(|(url, _)| safe_url(url).is_some());
            if target != link {
                if link.is_some() {
                    self.out.push_str("</a>");
                }
                if let Some((url, title)) = target {
                    let title = if title.is_empty() { String::new() } else { format!(" title=\"{}\"", escape(title)) };
                    let _ = write!(self.out, "<a href=\"{}\"{title}>", escape(url));
                }
                link = target;
            }
            while let Some((_, name)) = points.next_if(|(at, _)| *at <= segment.start) {
                let _ = write!(self.out, "<a name=\"{}\"></a>", escape(name));
            }
            self.segment(p, &segment);
        }
        if link.is_some() {
            self.out.push_str("</a>");
        }
        for (_, name) in points {
            let _ = write!(self.out, "<a name=\"{}\"></a>", escape(name));
        }
        if p.text.ends_with('\u{2028}') {
            self.out.push_str("<br>");
        }
    }

    fn segment(&mut self, p: &Paragraph, segment: &Segment<'a>) {
        let run = segment.run;
        let format = self.doc.char_format(p, run);
        // A link gets the look of its style from the reader by itself.
        let linked = segment.link.is_some() && run.style.as_ref().is_some_and(|s| s.0 == "Hyperlink");
        let probe = Run { len: 0, style: run.style.clone().filter(|_| linked), props: Default::default() };
        let base = self.reference.char_format(&Paragraph { style: self.known(&p.style), ..Paragraph::default() }, &probe);
        let sheet = self.doc.char_format(&Paragraph { style: p.style.clone(), ..Paragraph::default() }, &probe);
        let mut tags: Vec<String> = Vec::new();
        let mut tag = |on: bool, name: &str| {
            if on {
                tags.push(name.to_owned())
            }
        };
        tag(format.bold && !base.bold, "strong");
        tag(format.italic && !base.italic, "em");
        if format.underline.style != base.underline.style && format.underline.style != rt_document::UnderlineStyle::None {
            tag(true, &css::underline_tag(format.underline.style));
        }
        tag((format.strike || format.double_strike) && !(base.strike || base.double_strike), "s");
        tag(format.position == VerticalPosition::Superscript && base.position != format.position, "sup");
        tag(format.position == VerticalPosition::Subscript && base.position != format.position, "sub");
        let mut rules = css::chars(&format, &base);
        rules.extend(css::chars(&format, &sheet).into_iter().filter(|r| !rules.contains(r)).collect::<Vec<_>>());
        rules.retain(|_| !matches!(segment.piece, Piece::Object(Inline::Note(_))));
        let mut attributes = String::new();
        if format.hidden {
            attributes.push_str(" class=\"rt-hidden\"");
        }
        if format.language != base.language {
            let _ = write!(attributes, " lang=\"{}\"", escape(&format.language.0));
        }
        if !rules.is_empty() {
            if format.hidden {
                rules.push("display:none".into());
            }
            let _ = write!(attributes, " style=\"{}\"", rules.join(";"));
        } else if format.hidden {
            attributes.push_str(" style=\"display:none\"");
        }
        if !attributes.is_empty() {
            tags.push(format!("span{attributes}"));
        }
        for tag in &tags {
            let _ = write!(self.out, "<{tag}>");
        }
        match segment.piece {
            Piece::Text(text) => self.out.push_str(&escape(text)),
            Piece::Object(inline) => self.inline(inline),
        }
        for tag in tags.iter().rev() {
            let _ = write!(self.out, "</{}>", tag.split(' ').next().unwrap_or(tag));
        }
    }

    fn inline(&mut self, inline: &'a Inline) {
        match inline {
            Inline::Drawing(drawing) => self.drawing(drawing, 0),
            Inline::Field(field) => self.out.push_str(&escape(&field.result)),
            Inline::Unknown { fallback, .. } => self.out.push_str(&escape(fallback)),
            Inline::PageBreak => self.out.push_str("<br style=\"page-break-before:always\">"),
            Inline::ColumnBreak => self.out.push_str("<br style=\"break-before:column\">"),
            Inline::Note(id) => {
                if self.doc.notes.contains_key(id) && !self.notes.contains(id) {
                    self.notes.push(*id);
                    let n = self.notes.len();
                    let name = note_name(self.doc, *id, n);
                    let _ = write!(self.out, "<a class=\"sdfootnoteanc\" name=\"{name}anc\" href=\"#{name}sym\"><sup>{n}</sup></a>");
                }
            }
        }
    }

    fn drawing(&mut self, drawing: &'a Drawing, depth: usize) {
        match &drawing.kind {
            DrawingKind::Image { media, .. } => {
                let Some(media) = self.doc.media.get(media) else {
                    return self.out.push_str(&escape(&drawing.description));
                };
                let data = base64::engine::general_purpose::STANDARD.encode(&media.bytes);
                let _ = write!(
                    self.out,
                    "<img src=\"data:{};base64,{data}\" alt=\"{}\" style=\"width:{};height:{}\">",
                    escape(&media.mime),
                    escape(&drawing.description),
                    css::points(drawing.size.width),
                    css::points(drawing.size.height),
                );
            }
            DrawingKind::Shape(shape) => self.frames.push(&shape.blocks),
            DrawingKind::TextFrame { blocks, .. } => self.frames.push(blocks),
            DrawingKind::Group(children) if depth < 8 => children.iter().for_each(|(_, d)| self.drawing(d, depth + 1)),
            DrawingKind::Group(_) => {}
        }
    }

    fn notes_section(&mut self) {
        let mut next = 0;
        while let Some(id) = self.notes.get(next).copied() {
            next += 1;
            let Some(note) = self.doc.notes.get(&id) else { continue };
            let name = note_name(self.doc, id, next);
            let _ = writeln!(self.out, "<div id=\"{name}\">");
            let start = self.out.len();
            let blocks: Vec<&Arc<Block>> = note.blocks.iter().collect();
            self.blocks(&blocks, 1);
            // The number goes inside the first paragraph.
            let number = format!("<a class=\"sdfootnotesym\" name=\"{name}sym\" href=\"#{name}anc\">{next}</a>");
            let inside = self.out.get(start..).filter(|o| o.starts_with("<p")).and_then(|o| o.find('>')).map(|i| start + i + 1);
            self.out.insert_str(inside.unwrap_or(start), &number);
            self.out.push_str("</div>\n");
        }
    }

    /// Page headers and footers, marked the way LibreOffice marks them.
    fn page_part(&mut self, title: &str, blocks: Option<&'a Vec<Arc<Block>>>) {
        if let Some(blocks) = blocks {
            let _ = writeln!(self.out, "<div title=\"{title}\">");
            self.blocks(&blocks.iter().collect::<Vec<_>>(), 1);
            self.out.push_str("</div>\n");
        }
    }
}

fn note_name(doc: &Document, id: NoteId, number: usize) -> String {
    let endnote = doc.notes.get(&id).is_some_and(|n| n.kind == NoteKind::Endnote);
    format!("sd{}note{number}", if endnote { "end" } else { "foot" })
}
