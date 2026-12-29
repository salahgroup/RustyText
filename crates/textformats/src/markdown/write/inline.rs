//! The text of one paragraph: escaping and format marks.

use super::Writer;
use crate::html::safe_url;
use crate::walk::{self, Piece, Segment};
use base64::Engine;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use rt_document::{DrawingKind, Inline, Paragraph, UnderlineStyle, VerticalPosition};

/// Format marks in the order they are opened.
const BOLD: u8 = 1;
const ITALIC: u8 = 2;
const STRIKE: u8 = 4;
const UNDERLINE: u8 = 8;
const SUPER: u8 = 16;
const SUB: u8 = 32;
const ALL: [u8; 6] = [UNDERLINE, SUPER, SUB, STRIKE, BOLD, ITALIC];

fn mark(flag: u8, html: bool, closing: bool) -> &'static str {
    let pair = match flag {
        BOLD if html => ("<strong>", "</strong>"),
        BOLD => ("**", "**"),
        ITALIC if html => ("<em>", "</em>"),
        ITALIC => ("*", "*"),
        STRIKE if html => ("<del>", "</del>"),
        STRIKE => ("~~", "~~"),
        UNDERLINE => ("<u>", "</u>"),
        SUPER => ("<sup>", "</sup>"),
        _ => ("<sub>", "</sub>"),
    };
    if closing { pair.1 } else { pair.0 }
}

/// One stretch ready to be written: its format, link and escaped text.
struct Part {
    flags: u8,
    link: Option<(String, String)>,
    text: String,
    /// The characters a reader must find back, to check the marks were understood.
    plain: String,
}

fn escape(text: &str, in_table: bool, out: &mut String) {
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|i| chars.get(i)).copied();
        let after = chars.get(i + 1).copied();
        let needed = match c {
            '\\' | '`' | '*' | '[' | ']' | '~' => true,
            '_' => !(before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_alphanumeric)),
            '<' => after.is_none_or(|c| c.is_ascii_alphabetic() || "/!?".contains(c)),
            '&' => after.is_none_or(|c| c.is_ascii_alphanumeric() || c == '#'),
            '|' => in_table,
            _ => false,
        };
        if needed {
            out.push('\\');
        }
        match c {
            '\u{2028}' => out.push_str(if in_table { "<br>" } else { "\\\n" }),
            '\t' if i == 0 || after.is_none() => out.push_str("&#9;"),
            ' ' if i == 0 || after.is_none() || before == Some('\u{2028}') => out.push_str("&#32;"),
            '\u{ad}' => {}
            c => out.push(c),
        }
    }
}

/// Keeps a line from being taken for a heading, a list, a quote or a rule.
fn protect_line_start(line: &str) -> String {
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let at = match line.chars().next() {
        Some('#' | '>' | '-' | '+' | '=' | ':') => Some(0),
        _ if digits > 0 && line.get(digits..).is_some_and(|r| r.starts_with(['.', ')'])) => Some(digits),
        _ => None,
    };
    match at.and_then(|at| line.split_at_checked(at)) {
        Some((head, tail)) => format!("{head}\\{tail}"),
        None => line.to_owned(),
    }
}

/// Writes the parts, opening and closing marks as the format changes.
fn assemble(parts: &[Part], html: bool) -> String {
    let mut out = String::new();
    let mut open: Vec<u8> = Vec::new();
    let mut link: Option<&(String, String)> = None;
    let mut held = String::new();
    let close = |out: &mut String, open: &mut Vec<u8>, keep: usize| {
        while open.len() > keep {
            if let Some(flag) = open.pop() {
                out.push_str(mark(flag, html, true));
            }
        }
    };
    for part in parts {
        let body = part.text.trim_matches(' ');
        let (lead, tail) = if body.is_empty() { (part.text.as_str(), "") } else { part.text.split_once(body).unwrap_or(("", "")) };
        // Spaces alone carry no visible format: keep them outside the marks.
        if body.is_empty() && part.link.as_ref() == link {
            held.push_str(lead);
            continue;
        }
        let same_link = part.link.as_ref() == link;
        let keep = if same_link { open.iter().take_while(|&&f| part.flags & f != 0).count() } else { 0 };
        close(&mut out, &mut open, keep);
        if !same_link && let Some((url, title)) = link {
            link_end(&mut out, url, title);
        }
        out.push_str(&held);
        out.push_str(lead);
        if !same_link {
            link = part.link.as_ref();
            if link.is_some() {
                out.push('[');
            }
        }
        for flag in ALL {
            if part.flags & flag != 0 && !open.contains(&flag) {
                out.push_str(mark(flag, html, false));
                open.push(flag);
            }
        }
        out.push_str(body);
        held = tail.to_owned();
    }
    close(&mut out, &mut open, 0);
    if let Some((url, title)) = link {
        link_end(&mut out, url, title);
    }
    out.push_str(&held);
    out
}

fn link_end(out: &mut String, url: &str, title: &str) {
    let url = url.replace('<', "%3C").replace('>', "%3E").replace('\\', "%5C");
    let url = if url.contains([' ', '(', ')']) { format!("<{url}>") } else { url };
    let title = if title.is_empty() { String::new() } else { format!(" \"{}\"", title.replace('\\', "\\\\").replace('"', "\\\"")) };
    out.push_str(&format!("]({url}{title})"));
}

/// True when a Markdown reader gives back the same characters with bold, italic and strike where wanted.
fn understood(markdown: &str, parts: &[Part]) -> bool {
    let checked = BOLD | ITALIC | STRIKE;
    let wanted: Vec<(char, u8)> =
        parts.iter().flat_map(|p| p.plain.chars().map(|c| (c, p.flags & checked))).filter(|c| !c.0.is_whitespace()).collect();
    let mut found = Vec::new();
    let mut flags = [0u32; 3];
    for event in Parser::new_ext(&format!("x {markdown}"), super::super::options()) {
        match event {
            Event::Start(Tag::Strong) => flags[0] += 1,
            Event::End(TagEnd::Strong) => flags[0] = flags[0].saturating_sub(1),
            Event::Start(Tag::Emphasis) => flags[1] += 1,
            Event::End(TagEnd::Emphasis) => flags[1] = flags[1].saturating_sub(1),
            Event::Start(Tag::Strikethrough) => flags[2] += 1,
            Event::End(TagEnd::Strikethrough) => flags[2] = flags[2].saturating_sub(1),
            Event::Text(t) | Event::Code(t) => {
                let now = [BOLD, ITALIC, STRIKE].iter().zip(flags).filter(|f| f.1 > 0).fold(0, |all, f| all | f.0);
                found.extend(t.chars().filter(|c| !c.is_whitespace()).map(|c| (c, now)));
            }
            _ => {}
        }
    }
    // Footnote references and pictures are not text for the parser here, so only the order is compared.
    let mut found = found.into_iter().skip(1);
    wanted.iter().all(|w| found.any(|f| f == *w))
}

impl<'a> Writer<'a> {
    /// The paragraph as one Markdown block; line breaks become new lines.
    pub(super) fn inline(&mut self, p: &'a Paragraph, heading: bool) -> String {
        let text = self.marked(p, false);
        let text = if heading { text.replace("\\\n", "<br>").replace('#', "\\#") } else { text };
        text.split('\n').map(protect_line_start).collect::<Vec<_>>().join("\n")
    }

    pub(super) fn inline_in_table(&mut self, p: &'a Paragraph) -> String {
        self.marked(p, true)
    }

    fn marked(&mut self, p: &'a Paragraph, in_table: bool) -> String {
        let base = self.doc.mark_format(&Paragraph { style: p.style.clone(), ..Paragraph::default() });
        let mut parts = Vec::new();
        for segment in walk::segments(p).iter().filter(|s| !s.deleted()) {
            parts.extend(self.part(p, segment, &base, in_table));
        }
        let parts = merge(parts);
        let text = assemble(&parts, false);
        if understood(&text, &parts) { text } else { assemble(&parts, true) }
    }

    fn part(&mut self, p: &Paragraph, segment: &Segment<'a>, base: &rt_document::CharFormat, in_table: bool) -> Option<Part> {
        let format = self.doc.char_format(p, segment.run);
        if format.hidden {
            return None;
        }
        let mut flags = 0;
        let lined = |u: UnderlineStyle| u != UnderlineStyle::None;
        for (on, flag) in [
            (format.bold && !base.bold, BOLD),
            (format.italic && !base.italic, ITALIC),
            ((format.strike || format.double_strike) && !base.strike, STRIKE),
            (lined(format.underline.style) && !lined(base.underline.style) && segment.link.is_none(), UNDERLINE),
            (format.position == VerticalPosition::Superscript, SUPER),
            (format.position == VerticalPosition::Subscript, SUB),
        ] {
            if on {
                flags |= flag;
            }
        }
        let link = segment.link.and_then(|(url, title)| Some((safe_url(url)?.to_owned(), title.to_owned())));
        let code = format.font.to_ascii_lowercase().contains("mono") || format.font.starts_with("Courier");
        let mut text = String::new();
        let mut plain = String::new();
        match segment.piece {
            Piece::Text(t) if code && format.font != base.font && !t.contains(['`', '\u{2028}', '|']) && t.trim() == t => {
                text = format!("`{t}`");
                plain = t.to_owned();
            }
            Piece::Text(t) => {
                escape(t, in_table, &mut text);
                // `escape` protects the ends of each stretch; only the ends of the paragraph need it.
                if segment.start > 0 && !p.text.get(..segment.start).is_some_and(|b| b.ends_with('\u{2028}')) {
                    text = text.strip_prefix("&#32;").map_or(text.clone(), |r| format!(" {r}"));
                }
                if segment.start + t.len() < p.text.len() {
                    text = text.strip_suffix("&#32;").map_or(text.clone(), |r| format!("{r} "));
                }
                plain = t.replace(['\u{2028}', '\u{ad}'], "");
            }
            Piece::Object(inline) => {
                flags = 0;
                match inline {
                    Inline::Field(f) => escape(&f.result, in_table, &mut text),
                    Inline::Unknown { fallback, .. } => escape(fallback, in_table, &mut text),
                    Inline::PageBreak if !in_table => text.push_str("<!-- pagebreak -->"),
                    Inline::PageBreak | Inline::ColumnBreak => {}
                    Inline::Note(id) => {
                        self.notes.push(*id);
                        text = format!("[^{}]", self.notes.len());
                    }
                    Inline::Drawing(d) => {
                        let mut alt = String::new();
                        escape(&d.description, in_table, &mut alt);
                        let media = match &d.kind {
                            DrawingKind::Image { media, .. } => self.doc.media.get(media),
                            _ => None,
                        };
                        match media {
                            Some(m) => {
                                let data = base64::engine::general_purpose::STANDARD.encode(&m.bytes);
                                self.images.push(format!("data:{};base64,{data}", m.mime));
                                text = format!("![{alt}][image{}]", self.images.len());
                            }
                            None => text = alt,
                        }
                    }
                }
            }
        }
        (!text.is_empty()).then_some(Part { flags, link, text, plain })
    }
}

/// Joins neighbours that need the same marks.
fn merge(parts: Vec<Part>) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for part in parts {
        match out.last_mut() {
            Some(last) if last.flags == part.flags && last.link == part.link => {
                last.text.push_str(&part.text);
                last.plain.push_str(&part.plain);
            }
            _ => out.push(part),
        }
    }
    out
}
