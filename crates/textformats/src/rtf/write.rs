//! Writes RTF that LibreOffice and Word open.

mod head;
mod inline;
mod table;

use crate::build::MAX_TABLE_DEPTH;
use crate::walk::Numbering;
use rt_core::{Color, Length, Result};
use rt_document::{
    Alignment, Block, Border, BorderStyle, Document, LineSpacing, ListId, PageSetup, ParaFormat, Paragraph, Section, SectionStart, StyleId,
    TabAlign, TabLeader,
};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;

/// Appends text, with every character outside ASCII written as `\uN`.
fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\t' => out.push_str("\\tab "),
            '\u{2028}' | '\n' => out.push_str("\\line "),
            '\u{a0}' => out.push_str("\\~"),
            '\u{ad}' => out.push_str("\\-"),
            '\u{2011}' => out.push_str("\\_"),
            ' '..='~' => out.push(c),
            c if c.is_control() => {}
            c => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    let _ = write!(out, "\\u{}?", *unit as i16);
                }
            }
        }
    }
}

fn twips(length: Length) -> i64 {
    length.to_twips()
}

struct Writer<'a> {
    doc: &'a Document,
    out: String,
    fonts: Vec<String>,
    colors: Vec<Color>,
    /// Style numbers, paragraph and character styles sharing one sequence.
    styles: BTreeMap<StyleId, usize>,
    /// List to `\ls` number.
    lists: BTreeMap<ListId, usize>,
    /// Extra `\ls` numbers that start a list again: list, level, value.
    restarts: Vec<(ListId, u8, u32)>,
    /// The `\ls` in force for a restarted list.
    current: BTreeMap<ListId, usize>,
    numbering: Numbering,
    authors: Vec<String>,
    notes_open: bool,
    comments: usize,
    /// Content of text frames met in the current paragraph.
    frames: Vec<&'a [Arc<Block>]>,
}

/// Where paragraphs are written: how deep in tables, and whether the last one ends a cell.
#[derive(Clone, Copy)]
struct Place {
    depth: usize,
}

/// Writes a complete RTF file.
pub fn write(doc: &Document) -> Result<Vec<u8>> {
    let mut w = Writer::new(doc);
    w.body();
    let mut out = w.head();
    out.push_str(&w.out);
    out.push_str("}\n");
    Ok(out.into_bytes())
}

impl<'a> Writer<'a> {
    fn new(doc: &'a Document) -> Self {
        let mut styles = BTreeMap::from([(StyleId::normal(), 0)]);
        for id in doc.styles.styles.keys() {
            let next = styles.len();
            styles.entry(id.clone()).or_insert(next);
        }
        let lists = doc.lists.keys().enumerate().map(|(i, &id)| (id, i + 1)).collect();
        let default = doc.mark_format(&Paragraph::default()).font;
        Self {
            doc,
            out: String::new(),
            fonts: vec![default],
            colors: Vec::new(),
            styles,
            lists,
            restarts: Vec::new(),
            current: BTreeMap::new(),
            numbering: Numbering::default(),
            authors: vec!["Unknown".into()],
            notes_open: false,
            comments: 0,
            frames: Vec::new(),
        }
    }

    fn font(&mut self, name: &str) -> usize {
        match self.fonts.iter().position(|f| f == name) {
            Some(i) => i,
            None => {
                self.fonts.push(name.to_owned());
                self.fonts.len() - 1
            }
        }
    }

    /// Number in the colour table, whose first entry is "automatic".
    fn color(&mut self, color: Color) -> usize {
        match self.colors.iter().position(|&c| c == color) {
            Some(i) => i + 1,
            None => {
                self.colors.push(color);
                self.colors.len()
            }
        }
    }

    fn body(&mut self) {
        let sections = &self.doc.sections;
        for (i, section) in sections.iter().enumerate() {
            if i > 0 {
                self.out.push_str("\\sect\n");
            }
            self.section(section);
            let blocks: Vec<&Arc<Block>> = section.blocks.iter().collect();
            self.blocks(&blocks, Place { depth: 0 }, false);
        }
    }

    fn page(&mut self, page: &PageSetup) {
        let _ = write!(
            self.out,
            "\\pgwsxn{}\\pghsxn{}\\marglsxn{}\\margrsxn{}\\margtsxn{}\\margbsxn{}\\headery{}\\footery{}",
            twips(page.size.width),
            twips(page.size.height),
            twips(page.margins.left),
            twips(page.margins.right),
            twips(page.margins.top),
            twips(page.margins.bottom),
            twips(page.header_distance),
            twips(page.footer_distance),
        );
        if page.size.width > page.size.height {
            self.out.push_str("\\lndscpsxn");
        }
        if page.columns.count > 1 {
            let _ = write!(self.out, "\\cols{}\\colsx{}", page.columns.count, twips(page.columns.gap));
        }
        if let Some(start) = page.number_start {
            let _ = write!(self.out, "\\pgnrestart\\pgnstarts{start}");
        }
    }

    fn section(&mut self, section: &'a Section) {
        self.out.push_str("\\sectd");
        self.out.push_str(match section.start {
            SectionStart::Continuous => "\\sbknone",
            SectionStart::NewPage => "\\sbkpage",
            SectionStart::EvenPage => "\\sbkeven",
            SectionStart::OddPage => "\\sbkodd",
            SectionStart::NewColumn => "\\sbkcol",
        });
        let page = &section.page;
        self.page(page);
        if page.first_page_differs {
            self.out.push_str("\\titlepg");
        }
        self.out.push('\n');
        let even = if self.doc.settings.even_odd_headers { "headerl" } else { "" };
        for (name, parts) in [("header", &page.header), ("footer", &page.footer)] {
            let main = if even.is_empty() { name.to_owned() } else { format!("{name}r") };
            let even_name = if even.is_empty() { String::new() } else { format!("{name}l") };
            for (word, blocks) in [(main, &parts.default), (format!("{name}f"), &parts.first), (even_name, &parts.even)] {
                if let Some(blocks) = blocks.as_ref().filter(|_| !word.is_empty()) {
                    let _ = write!(self.out, "{{\\{word} ");
                    self.blocks(&blocks.iter().collect::<Vec<_>>(), Place { depth: 0 }, false);
                    self.out.push_str("}\n");
                }
            }
        }
    }

    /// Writes blocks; with `open_end` the last paragraph gets no `\par`, for a cell or a note to close it.
    fn blocks(&mut self, blocks: &[&'a Arc<Block>], place: Place, open_end: bool) {
        for (i, block) in blocks.iter().enumerate() {
            let last = open_end && i + 1 == blocks.len();
            match &***block {
                Block::Paragraph(p) => {
                    self.paragraph(p, place);
                    let frames = std::mem::take(&mut self.frames);
                    if !last || !frames.is_empty() {
                        self.out.push_str("\\par\n");
                    }
                    for (f, frame) in frames.iter().enumerate().filter(|_| place.depth < MAX_TABLE_DEPTH) {
                        let inner: Vec<_> = frame.iter().collect();
                        self.blocks(&inner, Place { depth: place.depth }, last && f + 1 == frames.len());
                    }
                }
                Block::Table(t) if place.depth < MAX_TABLE_DEPTH => self.table(t, place.depth + 1),
                Block::Table(_) => {}
            }
        }
        // A cell or note whose last block is a table still needs its closing paragraph.
        if open_end && matches!(blocks.last().map(|b| &***b), Some(Block::Table(_)) | None) {
            self.in_table(place.depth, "\\pard\\plain");
        }
    }

    fn in_table(&mut self, depth: usize, before: &str) {
        self.out.push_str(before);
        if depth > 0 {
            let _ = write!(self.out, "\\intbl\\itap{depth}");
        }
        self.out.push(' ');
    }

    fn paragraph(&mut self, p: &'a Paragraph, place: Place) {
        self.out.push_str("\\pard\\plain");
        if place.depth > 0 {
            let _ = write!(self.out, "\\intbl\\itap{}", place.depth);
        }
        let number = self.styles.get(&p.style).copied().unwrap_or(0);
        let _ = write!(self.out, "\\s{number}");
        let list = self.doc.list_of(p);
        if let Some(list) = list {
            let mut ls = self.current.get(&list.list).or_else(|| self.lists.get(&list.list)).copied().unwrap_or(0);
            if let Some(start) = list.restart {
                self.restarts.push((list.list, list.level, start));
                ls = self.lists.len() + self.restarts.len();
                self.current.insert(list.list, ls);
            }
            let _ = write!(self.out, "\\ls{ls}\\ilvl{}", list.level.min(8));
        }
        let format = self.doc.para_format(p);
        self.para_format(&format, list.is_some());
        if let Some((label, ..)) = self.numbering.label(self.doc, p) {
            self.out.push_str("{\\listtext ");
            escape(&label, &mut self.out);
            self.out.push_str("\\tab}");
        }
        self.content(p);
        // The format of the paragraph mark.
        let mark = self.doc.mark_format(p);
        self.out.push_str("\\plain");
        self.char_format(&mark);
        self.out.push(' ');
    }

    fn para_format(&mut self, f: &ParaFormat, listed: bool) {
        self.out.push_str(match f.alignment {
            Alignment::Start => "\\ql",
            Alignment::Center => "\\qc",
            Alignment::End => "\\qr",
            Alignment::Justify => "\\qj",
            Alignment::Distribute => "\\qd",
        });
        for (word, value) in
            [("li", f.indent_start), ("ri", f.indent_end), ("fi", f.indent_first), ("sb", f.space_before), ("sa", f.space_after)]
        {
            if value.0 != 0 || listed && matches!(word, "li" | "fi") {
                let _ = write!(self.out, "\\{word}{}", twips(value));
            }
        }
        match f.line_spacing {
            LineSpacing::Proportional(1.0) => {}
            LineSpacing::Proportional(x) => {
                let _ = write!(self.out, "\\sl{}\\slmult1", (x * 240.0).round().clamp(1.0, 31_680.0) as i64);
            }
            LineSpacing::AtLeast(l) => {
                let _ = write!(self.out, "\\sl{}\\slmult0", twips(l));
            }
            LineSpacing::Exact(l) => {
                let _ = write!(self.out, "\\sl-{}\\slmult0", twips(l));
            }
        }
        for (on, word) in [
            (f.keep_together, "\\keep"),
            (f.keep_with_next, "\\keepn"),
            (f.page_break_before, "\\pagebb"),
            (f.orphans > 0 || f.widows > 0, "\\widctlpar"),
            (f.orphans == 0 && f.widows == 0, "\\nowidctlpar"),
            (f.hyphenate, "\\hyphpar"),
            (f.right_to_left, "\\rtlpar"),
            (f.contextual_spacing, "\\contextualspace"),
        ] {
            if on {
                self.out.push_str(word);
            }
        }
        if f.outline_level > 0 {
            let _ = write!(self.out, "\\outlinelevel{}", f.outline_level - 1);
        }
        for (word, line) in [("brdrt", f.borders.top), ("brdrb", f.borders.bottom), ("brdrl", f.borders.start), ("brdrr", f.borders.end)] {
            self.border(word, line);
        }
        if let Some(fill) = f.shading.fill {
            let n = self.color(fill);
            let _ = write!(self.out, "\\cbpat{n}");
        }
        for tab in &f.tabs {
            self.out.push_str(match tab.leader {
                TabLeader::None => "",
                TabLeader::Dots => "\\tldot",
                TabLeader::Dashes => "\\tlhyph",
                TabLeader::Line => "\\tlul",
                TabLeader::MiddleDots => "\\tlmdot",
            });
            let word = match tab.align {
                TabAlign::Center => "\\tqc\\tx",
                TabAlign::End => "\\tqr\\tx",
                TabAlign::Decimal => "\\tqdec\\tx",
                TabAlign::Bar => "\\tb",
                TabAlign::Start | TabAlign::Clear => "\\tx",
            };
            let _ = write!(self.out, "{word}{}", twips(tab.position));
        }
    }

    fn border(&mut self, side: &str, line: Option<Border>) {
        let Some(line) = line.filter(|l| l.style != BorderStyle::None) else { return };
        let style = match line.style {
            BorderStyle::Double => "brdrdb",
            BorderStyle::Thick => "brdrth",
            BorderStyle::Dotted => "brdrdot",
            BorderStyle::Dashed => "brdrdash",
            BorderStyle::DotDash => "brdrdashd",
            BorderStyle::DotDotDash => "brdrdashdd",
            BorderStyle::Triple => "brdrtriple",
            BorderStyle::Wave => "brdrwavy",
            BorderStyle::Inset => "brdrinset",
            BorderStyle::Outset => "brdroutset",
            BorderStyle::Ridge => "brdremboss",
            BorderStyle::Groove => "brdrengrave",
            _ => "brdrs",
        };
        let _ = write!(self.out, "\\{side}\\{style}\\brdrw{}", twips(line.width));
        if let Some(color) = line.color {
            let n = self.color(color);
            let _ = write!(self.out, "\\brdrcf{n}");
        }
        if line.padding.0 != 0 {
            let _ = write!(self.out, "\\brsp{}", twips(line.padding));
        }
    }
}
