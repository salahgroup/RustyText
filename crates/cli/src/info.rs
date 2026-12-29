//! `info` and `text`.

use crate::args::{Info, Text};
use crate::failure::{self, Failure, OUTPUT};
use crate::office::{Office, guard, read_file};
use rt_document::{Block, Document, DrawingKind, Inline};
use rt_files::Format;
use serde::Serialize;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

/// What `info` says about one document.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Description {
    pub file: String,
    pub format: String,
    pub title: String,
    pub author: String,
    /// Absent when the document cannot be laid out.
    pub pages: Option<usize>,
    pub sections: usize,
    pub paragraphs: usize,
    pub words: usize,
    pub characters: usize,
    pub tables: usize,
    pub images: usize,
    pub notes: usize,
    pub comments: usize,
}

fn open(office: &dyn Office, path: &Path) -> Result<(Document, Format), Failure> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    guard(|| office.open(&read_file(path)?, &name)).map_err(|e| Failure::input(path, e))
}

pub fn describe(office: &dyn Office, path: &Path) -> Result<Description, Failure> {
    let (document, format) = open(office, path)?;
    let pages = guard(|| office.lay_out(&document, &path.to_string_lossy()).map(|p| p.count())).ok();
    let text = document.plain_text();
    let (paragraphs, tables, images) = count(&document);
    Ok(Description {
        file: path.display().to_string(),
        format: format!("{format:?}"),
        title: document.meta.title.clone(),
        author: document.meta.author.clone(),
        pages,
        sections: document.sections.len(),
        paragraphs,
        words: text.split_whitespace().count(),
        characters: text.chars().filter(|&c| c != '\n').count(),
        tables,
        images,
        notes: document.notes.len(),
        comments: document.comments.len(),
    })
}

/// Paragraphs, tables and pictures of the body. No recursion: a hostile file may nest deeply.
fn count(document: &Document) -> (usize, usize, usize) {
    let (mut paragraphs, mut tables, mut images) = (0, 0, 0);
    let mut left: Vec<&Arc<Block>> = document.sections.iter().flat_map(|s| &s.blocks).collect();
    while let Some(block) = left.pop() {
        match &**block {
            Block::Table(table) => {
                tables += 1;
                left.extend(table.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks));
            }
            Block::Paragraph(paragraph) => {
                paragraphs += 1;
                for inline in &paragraph.inlines {
                    let Inline::Drawing(drawing) = inline else { continue };
                    match &drawing.kind {
                        DrawingKind::Image { .. } => images += 1,
                        DrawingKind::TextFrame { blocks, .. } => left.extend(blocks),
                        DrawingKind::Shape(shape) => left.extend(&shape.blocks),
                        DrawingKind::Group(_) => {}
                    }
                }
            }
        }
    }
    (paragraphs, tables, images)
}

fn readable(d: &Description) -> String {
    let pages = d.pages.map_or("unknown".into(), |p| p.to_string());
    format!(
        "{}\n  format: {}\n  title: {}\n  author: {}\n  pages: {pages}\n  sections: {}\n  paragraphs: {}\n  words: {}\n  \
         characters: {}\n  tables: {}\n  images: {}\n  notes: {}\n  comments: {}\n",
        d.file, d.format, d.title, d.author, d.sections, d.paragraphs, d.words, d.characters, d.tables, d.images, d.notes, d.comments
    )
}

/// Writes to the standard output; a reader that left, as `head` does, is not an error.
pub fn print(out: &mut dyn Write, text: &str) -> Result<(), Failure> {
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(Failure::output(Path::new("standard output"), e)),
        _ => Ok(()),
    }
}

pub fn info(options: &Info, office: &dyn Office, out: &mut dyn Write, errors: &mut dyn Write) -> u8 {
    let mut described = Vec::new();
    let mut code = crate::for_each(&options.inputs, errors, |path| {
        let description = describe(office, path)?;
        if !options.json {
            print(out, &readable(&description))?;
        }
        described.push(description);
        Ok(())
    });
    if options.json {
        let written = serde_json::to_string_pretty(&described)
            .map_err(|e| Failure::output(Path::new("standard output"), e))
            .and_then(|json| print(out, &(json + "\n")));
        if let Err(problem) = written {
            failure::report(errors, &problem);
            code = code.max(OUTPUT);
        }
    }
    code
}

/// Like `head`, names each file when there are several.
pub fn text(options: &Text, office: &dyn Office, out: &mut dyn Write, errors: &mut dyn Write) -> u8 {
    crate::for_each(&options.inputs, errors, |path| {
        let (document, _) = open(office, path)?;
        if options.inputs.len() > 1 {
            print(out, &format!("==> {} <==\n", path.display()))?;
        }
        print(out, &(document.plain_text() + "\n"))
    })
}
