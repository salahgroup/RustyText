//! Fonts of the scene, loaded once per face and variation.

use krilla::text::{Font, Tag};
use rt_core::{Error, Result};
use rt_scene::{FontId, FontSource};
use skrifa::raw::TableProvider;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Axes of a variable font beyond this come from a damaged file.
const MAX_AXES: usize = 64;

/// A face ready to be embedded.
pub struct Face {
    pub font: Font,
    /// Glyph ids from this on do not exist.
    pub glyph_count: u32,
    /// Its licence forbids embedding it, which PDF/A requires to respect.
    pub restricted: bool,
    /// Set once the missing glyph has been given its stand-in character.
    pub primed: Cell<bool>,
}

type Key = (FontId, Vec<([u8; 4], u32)>);

pub struct Fonts<'a> {
    source: &'a dyn FontSource,
    faces: HashMap<Key, Rc<Face>>,
}

impl<'a> Fonts<'a> {
    pub fn new(source: &'a dyn FontSource) -> Self {
        Self { source, faces: HashMap::new() }
    }

    pub fn get(&mut self, id: FontId, variations: &[([u8; 4], f32)]) -> Result<Rc<Face>> {
        let axes: Vec<_> = variations.iter().take(MAX_AXES).filter(|(_, v)| v.is_finite()).collect();
        let key = (id, axes.iter().map(|(tag, v)| (*tag, v.to_bits())).collect());
        if let Some(face) = self.faces.get(&key) {
            return Ok(face.clone());
        }
        let coordinates: Vec<_> = axes.iter().map(|(tag, v)| (Tag::new(tag), *v)).collect();
        let face = Rc::new(self.load(id, &coordinates)?);
        self.faces.insert(key, face.clone());
        Ok(face)
    }

    fn load(&self, id: FontId, coordinates: &[(Tag, f32)]) -> Result<Face> {
        let invalid = |reason: &str| Error::invalid(format!("font {}", id.0), reason);
        let (bytes, index) = self.source.font(id).ok_or_else(|| invalid("missing"))?;
        let parsed = skrifa::FontRef::from_index(&bytes, index).map_err(|_| invalid("unreadable"))?;
        let glyph_count = u32::from(parsed.maxp().map_err(|_| invalid("no glyph count"))?.num_glyphs());
        // The range of the specification; positions are divided by it.
        if !parsed.head().is_ok_and(|head| (16..=16_384).contains(&head.units_per_em())) {
            return Err(invalid("units per em"));
        }
        let restricted = parsed.os2().is_ok_and(|os2| os2.fs_type() & 0xF == 2);
        let data: Arc<dyn AsRef<[u8]> + Send + Sync> = bytes.clone();
        let font = Font::new_variable(data.into(), index, coordinates).ok_or_else(|| invalid("unsupported"))?;
        Ok(Face { font, glyph_count, restricted, primed: Cell::new(false) })
    }
}
