//! From a document to pages: shaping, line breaking, pagination, and the way back from a point to a position.

mod borders;
mod compat;
mod context;
mod fields;
mod floats;
mod flow_table;
mod flow_text;
mod incremental;
mod limits;
mod measure;
mod merged;
mod navigate;
mod notes;
mod numbering;
mod objects;
mod pages;
mod paginate;
mod paint;
mod place;
mod query;
mod table;
mod text;
mod types;
mod units;

pub use objects::TextArea;

use context::TextEnv;
use incremental::Previous;
use measure::{Cache, Measurer};
use pages::PageBuild;
use paginate::{Known, Pager, Paginated};
use rt_core::Language;
use rt_document::{Document, ListDef, ListId, Settings, StyleSheet};
use rt_fonts::FontStore;
use rt_scene::Page;
use std::collections::BTreeMap;
use std::sync::Arc;
use web_time::{Duration, Instant};

/// Custom property of a document whose paragraphs keep the larger of two neighbouring spaces, as DOCX files do.
pub const COLLAPSE_SPACING: &str = "rt:collapse-spacing";
/// Custom property of a document read from a `.docx`, for the rules LibreOffice applies to those files only.
/// [`COLLAPSE_SPACING`] does not tell: some OpenDocument files collapse too.
pub const FROM_DOCX: &str = "rt:docx";
/// Custom property of a document that sums two neighbouring spaces all the same: the
/// `doNotUseHTMLParagraphAutoSpacing` setting of Word.
pub const ADD_SPACING: &str = "rt:add-spacing";
/// Custom property of a document whose justified lines may narrow their spaces, as Word 2013 and later do.
pub const SHRINK_JUSTIFIED: &str = "rt:shrink-justified";

/// Byte offsets where a word may be cut, in the language given.
pub type Hyphenator = Arc<dyn Fn(&str, &Language) -> Vec<usize> + Send + Sync>;

/// Keeps what it has already computed: laying out again after a small change only redoes the blocks that changed.
pub struct Engine {
    pub fonts: FontStore,
    pub options: Options,
    hyphenator: Option<Hyphenator>,
    state: State,
}

#[derive(Default)]
struct State {
    cache: Cache,
    shaper: text::Shaper,
    /// What the cached boxes were computed with, besides their block.
    inputs: Option<Inputs>,
    known: Known,
    previous: Option<Previous>,
    pages: Vec<Arc<Page>>,
    bookmarks: paint::Bookmarks,
    shaped: usize,
}

struct Inputs {
    styles: Arc<StyleSheet>,
    lists: Arc<BTreeMap<ListId, ListDef>>,
    settings: Settings,
    options: Options,
    /// The compatibility properties, which live in the metadata until the model has a place for them.
    word: [bool; 4],
}

fn word_rules(doc: &Document) -> [bool; 4] {
    [COLLAPSE_SPACING, FROM_DOCX, ADD_SPACING, SHRINK_JUSTIFIED].map(|key| doc.meta.custom.contains_key(key))
}

impl Inputs {
    fn same(&self, doc: &Document, options: &Options) -> bool {
        Arc::ptr_eq(&self.styles, &doc.styles)
            && Arc::ptr_eq(&self.lists, &doc.lists)
            && self.settings == doc.settings
            && self.options == *options
            && self.word == word_rules(doc)
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Options {
    /// Shows tracked changes; otherwise lays out the final text.
    pub show_revisions: bool,
    /// Shows spaces, tabs and paragraph marks.
    pub show_marks: bool,
    /// Lays out for paper or PDF: placeholders keep their room but are not drawn.
    pub printing: bool,
    pub file_name: Option<String>,
    /// Day used by date fields, as days since 1970-01-01, and minutes since midnight.
    pub now: (i64, u32),
}

/// Result of a layout. Cheap to clone; unchanged pages are the same `Arc` as before.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub pages: Vec<Arc<Page>>,
    placed: Arc<Vec<Arc<PageBuild>>>,
    outline: Vec<(u8, String, usize)>,
    complete: bool,
}

/// Movement of the caret that depends on the lines on screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Move {
    LineUp,
    LineDown,
    LineStart,
    LineEnd,
    PageUp,
    PageDown,
}

impl Layout {
    /// Headings with their level and page index, for the outline of a PDF.
    pub fn outline(&self) -> &[(u8, String, usize)] {
        &self.outline
    }

    /// False while [`Engine::layout_for`] has pages left to do.
    pub fn is_complete(&self) -> bool {
        self.complete
    }
}

impl Engine {
    pub fn new(fonts: FontStore) -> Self {
        Self { fonts, options: Options::default(), hyphenator: None, state: State::default() }
    }

    /// Sets the function that says where words may be cut; used by paragraphs that ask for hyphenation.
    pub fn set_hyphenator(&mut self, hyphenator: Option<Hyphenator>) {
        self.hyphenator = hyphenator;
        self.state.cache.clear();
    }

    /// Forgets what was computed, for use after fonts are added to the store.
    pub fn reset(&mut self) {
        self.state = State::default();
    }

    /// Number of paragraphs shaped by the last layout: the others came from the cache.
    pub fn shaped_paragraphs(&self) -> usize {
        self.state.shaped
    }

    /// Lays the whole document out.
    pub fn layout(&mut self, doc: &Document) -> Layout {
        self.advance(doc, None)
    }

    /// Works for about `budget` and returns the pages ready so far, the first ones at once. Call again with the same
    /// document until [`Layout::is_complete`]; a changed document is taken up from the change. Page counts shown
    /// before the end are estimates.
    pub fn layout_for(&mut self, doc: &Document, budget: Duration) -> Layout {
        self.advance(doc, Instant::now().checked_add(budget))
    }

    fn advance(&mut self, doc: &Document, mut deadline: Option<Instant>) -> Layout {
        let state = &mut self.state;
        if !state.inputs.as_ref().is_some_and(|i| i.same(doc, &self.options)) {
            state.cache.clear();
            state.previous = None;
            state.inputs = Some(Inputs {
                styles: doc.styles.clone(),
                lists: doc.lists.clone(),
                settings: doc.settings.clone(),
                options: self.options.clone(),
                word: word_rules(doc),
            });
        }
        let numbers = numbering::number(doc);
        let mut previous = state.previous.take();
        let mut passes = 0;
        state.shaped = 0;
        let (result, used, partial) = loop {
            let plan = previous.as_ref().and_then(|p| p.plan(doc, &numbers));
            state.cache.begin();
            let env = TextEnv {
                doc,
                store: &self.fonts,
                shaper: &mut state.shaper,
                options: &self.options,
                hyphenator: self.hyphenator.as_ref(),
            };
            let mut measurer =
                Measurer { env, cache: &mut state.cache, numbers: &numbers, used: Default::default(), shaped: 0, nesting: 0 };
            let mut pager = Pager::new(&mut measurer, &state.known);
            pager.deadline = deadline;
            pager.reuse = previous.as_ref().zip(plan.as_ref()).map(|(p, plan)| p.reuse(plan));
            let result = pager.run(plan.as_ref().map(|p| p.from));
            let mut used = measurer.used;
            state.shaped += measurer.shaped;
            // What the pages taken back depend on still counts.
            if let Some(old) = previous.as_ref().filter(|_| plan.is_some()) {
                used.count |= old.used.count;
                used.bookmark_pages |= old.used.bookmark_pages;
            }
            passes += 1;
            if !result.complete {
                // Guessed once, so that the pages of different steps agree.
                if state.known.count == 0 {
                    state.known.count = estimated_pages(doc, &result);
                }
                break (result, used, true);
            }
            let count = u32::try_from(result.pages.len()).unwrap_or(u32::MAX);
            // Page counts and page references are only known afterwards.
            let stale = used.count && count != state.known.count
                || used.bookmark_pages && result.found.bookmark_pages != state.known.bookmark_pages;
            state.known = Known { count, bookmark_pages: result.found.bookmark_pages.clone() };
            if !stale || passes >= 3 {
                break (result, used, plan.is_some());
            }
            previous = None;
            // The pages were all there a moment ago: they are not taken back to meet the budget.
            deadline = None;
        };
        if partial {
            state.cache.trim();
        } else {
            state.cache.sweep();
        }
        let old = previous.map(|p| p.result).unwrap_or_default();
        let pages = paint_pages(state, &old, &result);
        let placed = Arc::new(result.pages.clone());
        let outline = result.found.outline.clone();
        let complete = result.complete;
        state.previous = Some(Previous::new(doc, numbers, used, result));
        Layout { pages, placed, outline, complete }
    }
}

/// Total pages, from the share of the body laid out so far.
fn estimated_pages(doc: &Document, partial: &Paginated) -> u32 {
    let blocks: usize = doc.sections.iter().map(|s| s.blocks.len()).sum();
    let done = partial.marks.last().copied().flatten().map_or(1, |m| m.block.max(1));
    u32::try_from((partial.pages.len() * blocks).div_ceil(done)).unwrap_or(u32::MAX)
}

/// Paints the pages that changed; the others keep their `Arc`.
fn paint_pages(state: &mut State, old: &Paginated, new: &Paginated) -> Vec<Arc<Page>> {
    let same_links = new.found.bookmarks == state.bookmarks;
    let old_pages = std::mem::take(&mut state.pages);
    let same = |a: &PageBuild, b: &PageBuild| {
        a.size == b.size && a.background == b.background && a.borders == b.borders && a.body == b.body && a.items == b.items
    };
    let pages: Vec<Arc<Page>> = new
        .pages
        .iter()
        .enumerate()
        .map(|(i, build)| {
            let kept = old
                .pages
                .get(i)
                .zip(old_pages.get(i))
                .filter(|(old, page)| (same_links || page.links.is_empty()) && (Arc::ptr_eq(old, build) || same(old, build)));
            kept.map_or_else(|| Arc::new(paint::page(build, &new.found.bookmarks)), |(_, page)| page.clone())
        })
        .collect();
    state.pages = pages.clone();
    state.bookmarks = new.found.bookmarks.clone();
    pages
}
