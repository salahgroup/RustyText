//! Font store: bundled faces, system faces, substitution and fallback.

mod bundled;
mod metrics;
mod substitute;
#[cfg(not(target_arch = "wasm32"))]
mod system;

pub use metrics::FontMetrics;
pub use substitute::Class;

use rt_scene::{FontId, FontSource};
use skrifa::{FontRef, MetadataProvider};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

/// Largest font file accepted, from a document or from the system.
const MAX_FONT_BYTES: usize = 64 << 20;
/// Faces read from one collection file.
const MAX_FACES_PER_FILE: u32 = 256;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FaceQuery<'a> {
    pub family: &'a str,
    pub bold: bool,
    pub italic: bool,
}

/// A face chosen for a query, and what the renderer must fake because the family lacks it.
#[derive(Clone, PartialEq, Debug)]
pub struct Face {
    pub id: FontId,
    pub family: String,
    pub fake_bold: bool,
    pub fake_italic: bool,
    pub variations: Vec<([u8; 4], f32)>,
}

#[derive(Clone)]
enum Source {
    Static(&'static [u8]),
    Owned(Arc<Vec<u8>>),
    #[cfg(not(target_arch = "wasm32"))]
    File(std::path::PathBuf),
}

#[derive(Clone)]
struct Entry {
    family: String,
    bold: bool,
    italic: bool,
    /// Range of the `wght` axis of a variable font.
    weights: Option<(f32, f32)>,
    index: u32,
    source: Source,
    loaded: OnceLock<Option<Arc<Vec<u8>>>>,
}

impl Entry {
    fn bytes(&self) -> Option<Arc<Vec<u8>>> {
        self.loaded
            .get_or_init(|| match &self.source {
                Source::Static(bytes) => Some(Arc::new(bytes.to_vec())),
                Source::Owned(bytes) => Some(bytes.clone()),
                #[cfg(not(target_arch = "wasm32"))]
                Source::File(path) => system::read(path),
            })
            .clone()
    }

    /// Reads the bytes without keeping a copy, to look into many faces cheaply.
    fn with_bytes<T>(&self, f: impl FnOnce(&[u8]) -> T) -> Option<T> {
        match (&self.source, self.loaded.get()) {
            (_, Some(bytes)) => bytes.as_deref().map(|b| f(b)),
            (Source::Static(bytes), None) => Some(f(bytes)),
            _ => self.bytes().map(|b| f(&b)),
        }
    }
}

#[derive(Clone, Default)]
pub struct FontStore {
    entries: Vec<Entry>,
    /// Lower-case family name to the indexes of its faces.
    families: BTreeMap<String, Vec<usize>>,
}

impl FontStore {
    /// Only the fonts shipped with RustyText: same result on every machine. Used by the tests and on the web.
    pub fn bundled() -> Self {
        let mut store = Self::default();
        for &(family, bold, italic, bytes) in bundled::FACES {
            store.push(Entry {
                family: family.into(),
                bold,
                italic,
                weights: None,
                index: 0,
                source: Source::Static(bytes),
                loaded: OnceLock::new(),
            });
        }
        store
    }

    /// Bundled fonts plus those of the system.
    pub fn with_system() -> Self {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))] // The web has no system fonts to add.
        let mut store = Self::bundled();
        #[cfg(not(target_arch = "wasm32"))]
        for entry in system::entries() {
            // A bundled family wins: the layout must not depend on the version installed.
            if !store.has_bundled_family(&entry.family) {
                store.push(entry);
            }
        }
        store
    }

    /// Adds the faces of a font file, such as one embedded in a document.
    pub fn add(&mut self, bytes: Vec<u8>) {
        if bytes.len() > MAX_FONT_BYTES {
            return;
        }
        let bytes = Arc::new(bytes);
        for index in 0..MAX_FACES_PER_FILE {
            let Ok(font) = FontRef::from_index(&bytes, index) else { break };
            if let Some(entry) = describe(&font, index, Source::Owned(bytes.clone())) {
                self.push(entry);
            }
        }
    }

    /// Families that can be offered to the user, sorted.
    pub fn families(&self) -> Vec<String> {
        let mut names: Vec<String> =
            self.families.values().filter_map(|faces| self.entries.get(*faces.first()?)).map(|e| e.family.clone()).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// True when the family itself is present, without substitution.
    pub fn has_family(&self, family: &str) -> bool {
        self.families.contains_key(&family.trim().to_lowercase())
    }

    /// Never fails: an unknown family gives its metric-compatible twin (Calibri → Carlito), else a default.
    pub fn select(&self, query: FaceQuery<'_>) -> Option<Face> {
        substitute::candidates(query.family).iter().find_map(|name| self.best(name, query))
    }

    /// A face that has `c`, close to `query`, when the chosen one lacks it.
    pub fn fallback(&self, c: char, query: FaceQuery<'_>) -> Option<Face> {
        let class = Class::of(query.family);
        let preferred = [class.default_family(), "DejaVu Sans", "Liberation Serif", "Liberation Sans"];
        let by_name = preferred.iter().filter_map(|name| self.best(name, query)).find(|face| self.covers(face.id, c));
        by_name.or_else(|| {
            let entry = self.entries.iter().position(|e| e.with_bytes(|b| has_char(b, e.index, c)) == Some(true))?;
            let family = self.entries.get(entry)?.family.clone();
            self.best(&family, query).filter(|face| self.covers(face.id, c)).or_else(|| self.face(entry, query))
        })
    }

    /// True when the face has a glyph for `c`.
    pub fn covers(&self, id: FontId, c: char) -> bool {
        self.entry(id).and_then(|e| e.with_bytes(|b| has_char(b, e.index, c))) == Some(true)
    }

    /// Vertical measures of a face, in font units.
    pub fn metrics(&self, id: FontId) -> Option<FontMetrics> {
        let entry = self.entry(id)?;
        entry.with_bytes(|b| FontRef::from_index(b, entry.index).ok().map(|f| FontMetrics::read(&f)))?
    }

    /// Height of the ink of a character above the baseline, in font units.
    pub fn glyph_top(&self, id: FontId, c: char) -> Option<f64> {
        let entry = self.entry(id)?;
        entry.with_bytes(|b| {
            let font = FontRef::from_index(b, entry.index).ok()?;
            let glyph = font.charmap().map(c)?;
            let metrics = font.glyph_metrics(skrifa::instance::Size::unscaled(), skrifa::instance::LocationRef::default());
            metrics.bounds(glyph).map(|b| f64::from(b.y_max))
        })?
    }

    fn entry(&self, id: FontId) -> Option<&Entry> {
        self.entries.get(usize::try_from(id.0).ok()?)
    }

    fn push(&mut self, entry: Entry) {
        self.families.entry(entry.family.to_lowercase()).or_default().push(self.entries.len());
        self.entries.push(entry);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn has_bundled_family(&self, family: &str) -> bool {
        bundled::FACES.iter().any(|f| f.0.eq_ignore_ascii_case(family))
    }

    fn best(&self, family: &str, query: FaceQuery<'_>) -> Option<Face> {
        let faces = self.families.get(&family.to_lowercase())?;
        let score = |i: &usize| {
            self.entries.get(*i).map_or(0, |e| {
                let weight = e.bold == query.bold || e.weights.is_some();
                // Later faces (embedded in the document) win a tie.
                u8::from(e.italic == query.italic) * 4 + u8::from(weight) * 2 + u8::from(!e.italic || query.italic)
            })
        };
        self.face(*faces.iter().max_by_key(|i| score(i))?, query)
    }

    fn face(&self, index: usize, query: FaceQuery<'_>) -> Option<Face> {
        let entry = self.entries.get(index)?;
        let mut face = Face {
            id: FontId(u32::try_from(index).ok()?),
            family: entry.family.clone(),
            fake_bold: query.bold && !entry.bold,
            fake_italic: query.italic && !entry.italic,
            variations: Vec::new(),
        };
        if let Some((min, max)) = entry.weights {
            let wanted: f32 = if query.bold { 700.0 } else { 400.0 };
            face.variations.push((*b"wght", wanted.max(min).min(max)));
            face.fake_bold = query.bold && max < 600.0;
        }
        Some(face)
    }
}

impl FontSource for FontStore {
    fn font(&self, id: FontId) -> Option<(Arc<Vec<u8>>, u32)> {
        let entry = self.entry(id)?;
        Some((entry.bytes()?, entry.index))
    }

    /// Bundled and added faces, and the system faces already read: listing all of the others would load them all.
    fn files(&self) -> Vec<(Arc<Vec<u8>>, u32)> {
        let at_hand = |e: &&Entry| match &e.source {
            Source::Static(_) | Source::Owned(_) => true,
            #[cfg(not(target_arch = "wasm32"))]
            Source::File(_) => e.loaded.get().is_some(),
        };
        self.entries.iter().filter(at_hand).filter_map(|e| Some((e.bytes()?, e.index))).collect()
    }
}

fn has_char(bytes: &[u8], index: u32, c: char) -> bool {
    FontRef::from_index(bytes, index).ok().and_then(|f| f.charmap().map(c)).is_some_and(|g| g.to_u32() != 0)
}

fn describe(font: &FontRef<'_>, index: u32, source: Source) -> Option<Entry> {
    use skrifa::string::StringId;
    let name = |id| font.localized_strings(id).english_or_first().map(|s| s.to_string()).filter(|s| !s.is_empty());
    let family = name(StringId::TYPOGRAPHIC_FAMILY_NAME).or_else(|| name(StringId::FAMILY_NAME))?;
    let attributes = font.attributes();
    let weights = font.axes().iter().find(|a| a.tag() == skrifa::Tag::new(b"wght")).map(|a| (a.min_value(), a.max_value()));
    Some(Entry {
        family,
        bold: attributes.weight.value() >= 600.0,
        italic: attributes.style != skrifa::attribute::Style::Normal,
        weights,
        index,
        source,
        loaded: OnceLock::new(),
    })
}

#[cfg(test)]
mod tests;
