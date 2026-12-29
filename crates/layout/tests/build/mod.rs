//! Small documents for the tests, and the text of what was laid out.

#![allow(dead_code)] // Each test file uses a part of this.

use rt_core::Length;
use rt_document::*;
use rt_fonts::FontStore;
use rt_layout::{Engine, Layout};
use rt_scene::{GlyphRun, Item, Page};
use std::sync::Arc;

pub fn pt(v: f64) -> Length {
    Length::pt(v)
}

pub fn document(paragraphs: impl IntoIterator<Item = Paragraph>) -> Document {
    let mut doc = Document::new();
    doc.sections[0].blocks = paragraphs.into_iter().map(block).collect();
    doc
}

pub fn block(p: Paragraph) -> Arc<Block> {
    Arc::new(Block::Paragraph(p))
}

pub fn text(t: &str) -> Paragraph {
    Paragraph::new(t)
}

pub fn words(n: usize) -> String {
    "alpha beta gamma delta epsilon zeta eta theta".split_whitespace().cycle().take(n).collect::<Vec<_>>().join(" ")
}

pub fn lay(doc: &Document) -> Layout {
    Engine::new(FontStore::bundled()).layout(doc)
}

pub fn runs(page: &Page) -> Vec<&GlyphRun> {
    fn walk<'a>(items: &'a [Item], out: &mut Vec<&'a GlyphRun>) {
        for item in items {
            match item {
                Item::Glyphs(run) => out.push(run),
                Item::Group { items, .. } => walk(items, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&page.items, &mut out);
    out
}

/// Text of a page, one string per baseline from top to bottom, each read from left to right.
pub fn lines(page: &Page) -> Vec<String> {
    let mut runs = runs(page);
    runs.sort_by_key(|r| (r.origin.y, r.origin.x));
    let mut out: Vec<(Length, String)> = Vec::new();
    for run in runs {
        match out.last_mut() {
            Some((y, text)) if *y == run.origin.y => text.push_str(&run.text),
            _ => out.push((run.origin.y, run.text.to_string())),
        }
    }
    out.into_iter().map(|l| l.1.trim_end().to_owned()).collect()
}

pub fn all_text(layout: &Layout) -> Vec<Vec<String>> {
    layout.pages.iter().map(|p| lines(p)).collect()
}
