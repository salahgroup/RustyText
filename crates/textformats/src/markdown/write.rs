//! Writes Markdown meant to be read by people.

mod inline;

use crate::build::MAX_TABLE_DEPTH;
use crate::walk::{self, Numbering};
use rt_core::Result;
use rt_document::{Block, CellMerge, Document, Marker, NoteId, Paragraph, Table};
use std::fmt::Write;
use std::sync::Arc;

/// Writes a UTF-8 Markdown file.
pub fn write(doc: &Document) -> Result<Vec<u8>> {
    Ok(to_string(doc).into_bytes())
}

/// The document as Markdown. What Markdown cannot express is left out.
pub fn to_string(doc: &Document) -> String {
    let mut w = Writer {
        doc,
        out: String::new(),
        numbering: Numbering::default(),
        notes: Vec::new(),
        images: Vec::new(),
        lists: Vec::new(),
        last_list: None,
        alternate: false,
    };
    if !doc.meta.title.is_empty() || !doc.meta.author.is_empty() {
        w.out.push_str("---\n");
        for (name, value) in [("title", &doc.meta.title), ("author", &doc.meta.author)] {
            if !value.is_empty() {
                let _ = writeln!(w.out, "{name}: {}", value.replace(['\n', '\r'], " "));
            }
        }
        w.out.push_str("---\n\n");
    }
    let blocks: Vec<&Arc<Block>> = walk::body(doc).collect();
    w.blocks(&blocks);
    w.footnotes();
    w.definitions();
    let end = w.out.trim_end_matches('\n').len();
    w.out.truncate(end);
    w.out.push('\n');
    w.out
}

struct Writer<'a> {
    doc: &'a Document,
    out: String,
    numbering: Numbering,
    notes: Vec<NoteId>,
    /// Pictures, written once at the end so that the text stays readable.
    images: Vec<String>,
    /// Width of the marker of each open list level.
    lists: Vec<usize>,
    last_list: Option<rt_document::ListId>,
    /// Two lists that follow each other need different markers to stay apart.
    alternate: bool,
}

/// Consecutive paragraphs that share a block in Markdown.
#[derive(PartialEq, Clone, Copy)]
enum Group {
    Code,
    Quote,
    List,
    Other,
}

fn group(doc: &Document, p: &Paragraph) -> Group {
    match p.style.0.as_str() {
        _ if doc.list_of(p).is_some() => Group::List,
        "Code" => Group::Code,
        "Quote" => Group::Quote,
        _ => Group::Other,
    }
}

impl<'a> Writer<'a> {
    fn blocks(&mut self, blocks: &[&'a Arc<Block>]) {
        let mut at = 0;
        while let Some(block) = blocks.get(at) {
            match &***block {
                Block::Table(t) => {
                    self.table(t);
                    at += 1;
                }
                Block::Paragraph(p) => {
                    let kind = group(self.doc, p);
                    let run: Vec<&Paragraph> = blocks
                        .get(at..)
                        .into_iter()
                        .flatten()
                        .map_while(|b| b.as_paragraph())
                        .take_while(|p| group(self.doc, p) == kind)
                        .take(if kind == Group::Other { 1 } else { usize::MAX })
                        .collect();
                    at += run.len().max(1);
                    match kind {
                        Group::Code => self.code(&run),
                        Group::Quote => self.quote(&run),
                        Group::List => self.list(&run),
                        Group::Other => self.paragraph(p),
                    }
                }
            }
        }
    }

    fn code(&mut self, lines: &[&Paragraph]) {
        let lines: Vec<String> = lines.iter().map(|p| p.plain_text()).collect();
        let longest = lines.iter().flat_map(|l| l.split(|c| c != '`')).map(str::len).max().unwrap_or(0);
        let fence = "`".repeat(longest.max(2) + 1);
        let _ = writeln!(self.out, "{fence}\n{}\n{fence}\n", lines.join("\n"));
    }

    fn quote(&mut self, paragraphs: &[&'a Paragraph]) {
        for (i, p) in paragraphs.iter().enumerate() {
            if i > 0 {
                self.out.push_str(">\n");
            }
            let text = self.inline(p, false);
            for line in text.split('\n') {
                let _ = writeln!(self.out, "> {line}");
            }
        }
        self.out.push('\n');
    }

    fn list(&mut self, items: &[&'a Paragraph]) {
        self.lists.clear();
        for p in items {
            let Some(list) = self.doc.list_of(p) else { continue };
            let level = usize::from(list.level.min(8)).min(self.lists.len());
            if level == 0 && self.last_list.is_some_and(|l| l != list.list) {
                self.alternate = !self.alternate;
            }
            if level == 0 {
                self.last_list = Some(list.list);
            }
            let number = self.numbering.label(self.doc, p).map_or(1, |l| l.2);
            let marker = self.doc.lists.get(&list.list).and_then(|d| d.levels.get(usize::from(list.level))).map(|l| &l.marker);
            let marker = match marker {
                Some(Marker::Number { .. }) => format!("{number}{} ", if self.alternate { ")" } else { "." }),
                _ => format!("{} ", if self.alternate { "*" } else { "-" }),
            };
            self.lists.truncate(level);
            let indent: usize = self.lists.iter().sum();
            self.lists.push(marker.len());
            let mut text = self.inline(p, false);
            for (boxed, task) in [("☐ ", "[ ] "), ("☒ ", "[x] ")] {
                if let Some(rest) = text.strip_prefix(boxed) {
                    text = format!("{task}{rest}");
                }
            }
            let next_line = format!("\n{}", " ".repeat(indent + marker.len()));
            let _ = writeln!(self.out, "{}{marker}{}", " ".repeat(indent), text.replace('\n', &next_line));
        }
        self.out.push('\n');
    }

    fn paragraph(&mut self, p: &'a Paragraph) {
        self.last_list = None;
        let level = match p.style.0.as_str() {
            "Title" => Some(1),
            "Subtitle" => Some(2),
            other => other.strip_prefix("Heading").and_then(|l| l.parse::<usize>().ok()).map(|l| l.clamp(1, 6)),
        };
        if p.text.is_empty() {
            let ruled = p.props.borders.is_some_and(|b| b.bottom.is_some());
            if ruled {
                self.out.push_str("---\n\n");
            }
            return;
        }
        let text = self.inline(p, level.is_some());
        match level {
            Some(level) => {
                let _ = writeln!(self.out, "{} {text}\n", "#".repeat(level));
            }
            None => {
                let _ = writeln!(self.out, "{text}\n");
            }
        }
    }

    fn table(&mut self, table: &'a Table) {
        self.last_list = None;
        let columns = table.rows.iter().map(|r| r.cells.iter().map(|c| usize::from(c.span)).sum::<usize>()).max().unwrap_or(0).min(256);
        for (r, row) in table.rows.iter().enumerate() {
            let mut cells = Vec::new();
            let mut aligns = Vec::new();
            for cell in &row.cells {
                let mut lines = Vec::new();
                if cell.merge != CellMerge::Continue {
                    self.cell_lines(&cell.blocks, &mut lines, 0);
                }
                cells.push(lines.join("<br>").replace('\n', "<br>"));
                let first = cell.blocks.first().and_then(|b| b.as_paragraph());
                aligns.push(match first.map(|p| self.doc.para_format(p).alignment) {
                    Some(rt_document::Alignment::Center) => ":---:",
                    Some(rt_document::Alignment::End) => "---:",
                    _ => "---",
                });
                for _ in 1..cell.span.min(256) {
                    cells.push(String::new());
                    aligns.push("---");
                }
            }
            cells.resize(columns, String::new());
            aligns.resize(columns, "---");
            let _ = writeln!(self.out, "| {} |", cells.join(" | "));
            if r == 0 {
                let _ = writeln!(self.out, "| {} |", aligns.join(" | "));
            }
        }
        self.out.push('\n');
    }

    fn cell_lines(&mut self, blocks: &'a [Arc<Block>], lines: &mut Vec<String>, depth: usize) {
        for block in blocks {
            match &**block {
                Block::Paragraph(p) => lines.push(self.inline_in_table(p)),
                Block::Table(t) if depth < MAX_TABLE_DEPTH => {
                    t.rows.iter().flat_map(|r| &r.cells).for_each(|c| self.cell_lines(&c.blocks, lines, depth + 1))
                }
                Block::Table(_) => {}
            }
        }
    }

    fn footnotes(&mut self) {
        let mut next = 0;
        while let Some(id) = self.notes.get(next).copied() {
            next += 1;
            let Some(note) = self.doc.notes.get(&id) else { continue };
            let texts: Vec<String> = note.blocks.iter().filter_map(|b| b.as_paragraph()).map(|p| self.inline(p, false)).collect();
            let text = texts.join("\n\n");
            let text = text.trim_start_matches("&#9;").trim_start_matches("&#32;");
            let _ = writeln!(self.out, "[^{next}]: {}\n", text.replace('\n', "\n    "));
        }
    }

    fn definitions(&mut self) {
        for (i, url) in self.images.iter().enumerate() {
            let _ = writeln!(self.out, "[image{}]: {url}", i + 1);
        }
    }
}
