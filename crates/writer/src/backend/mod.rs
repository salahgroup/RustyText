//! The only door to layout, rendering, editing and files.

pub mod real;

use rt_core::{Length, Point, Rect, Result};
use rt_document::{Document, Media, MediaId, Position, Range};
use rt_editor::{Command, State};
use rt_files::Format;
use rt_layout::{Move, Options};
use rt_render::Image;
use rt_scene::Page;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A laid out document and the way between points and positions.
pub trait Paged: Send + Sync {
    fn pages(&self) -> &[Arc<Page>];
    fn hit(&self, page: usize, at: Point) -> Option<Position>;
    fn caret(&self, at: &Position) -> Option<(usize, Rect)>;
    fn selection(&self, range: &Range) -> Vec<(usize, Rect)>;
    fn go(&self, from: &Position, to: Move, goal: Option<Length>) -> Option<(Position, Length)>;
}

/// Lays out and paints; lives on the worker thread.
pub trait Typesetter {
    fn layout(&mut self, doc: &Document, options: &Options) -> Arc<dyn Paged>;
    fn render(&mut self, page: &Page, media: &BTreeMap<MediaId, Arc<Media>>, scale: f64) -> Image;
}

/// A document being edited, with its undo history.
pub trait Editing {
    fn document(&self) -> &Document;
    fn selection(&self) -> &Range;
    fn select(&mut self, range: Range);
    fn run(&mut self, command: Command) -> bool;
    /// Applies a change the command set lacks, as one undo step; `change` says whether it did anything.
    fn edit(&mut self, change: &mut dyn FnMut(&mut Document, &mut Range) -> bool) -> bool;
    fn undo(&mut self) -> bool;
    fn redo(&mut self) -> bool;
    fn state(&self) -> State;
}

/// Everything the application asks of the other crates.
pub trait Backend: Send + Sync {
    fn typesetter(&self) -> Box<dyn Typesetter>;
    fn editing(&self, document: Document) -> Box<dyn Editing>;
    /// Font families offered in the toolbar.
    fn families(&self) -> Vec<String>;

    fn open(&self, bytes: &[u8], name: &str) -> Result<(Document, Format)> {
        rt_files::open(bytes, name)
    }

    fn save(&self, document: &Document, format: Format) -> Result<Vec<u8>> {
        rt_files::save(document, format)
    }

    fn export_pdf(&self, document: &Document, archive: bool, bookmarks: bool) -> Result<Vec<u8>>;
}

/// The engine the application starts with.
pub fn default_backend() -> Arc<dyn Backend> {
    Arc::new(real::Real)
}
