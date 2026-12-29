//! What is kept between two pages, with a bound on its memory.

use crate::canvas::Bitmap;
use crate::picture::Picture;
use rt_document::{Media, MediaId};
use std::collections::HashMap;
use std::sync::Arc;
use tiny_skia::Pixmap;

const GLYPH_BYTES: usize = 64 << 20;
const PICTURE_BYTES: usize = 256 << 20;

/// One font file, face and set of variations.
#[derive(Clone)]
pub(crate) struct FaceData {
    pub data: Arc<Vec<u8>>,
    pub index: u32,
    pub variations: Vec<([u8; 4], f32)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GlyphKey {
    pub face: u32,
    pub glyph: u16,
    /// Bits of the size in pixels and of the horizontal stretch.
    pub size: u32,
    pub stretch: u32,
    pub bold: bool,
    pub italic: bool,
    /// Quarter of a pixel, across and down.
    pub subpixel: (u8, u8),
    /// Text colour, only for coloured glyphs.
    pub color: u32,
}

type FaceKey = (usize, u32, Vec<([u8; 4], u32)>);

/// A decoded picture with its halved copies, made on demand.
pub(crate) struct Decoded {
    /// Keeps the address used as key from being given to another picture.
    _media: Arc<Media>,
    pub picture: Option<Picture>,
    pub levels: Vec<Arc<Pixmap>>,
}

#[derive(Default)]
pub(crate) struct Cache {
    faces: HashMap<FaceKey, u32>,
    face_data: Vec<FaceData>,
    pub glyphs: HashMap<GlyphKey, Option<Arc<Bitmap>>>,
    pub glyph_bytes: usize,
    pub pictures: HashMap<(MediaId, usize), Decoded>,
    pub svg_rasters: HashMap<(usize, u32, u32), Arc<Pixmap>>,
    pub picture_bytes: usize,
}

impl Cache {
    pub fn face(&mut self, data: Arc<Vec<u8>>, index: u32, variations: &[([u8; 4], f32)]) -> (u32, FaceData) {
        let key = (Arc::as_ptr(&data) as usize, index, variations.iter().map(|(t, v)| (*t, v.to_bits())).collect());
        let next = self.face_data.len() as u32;
        let id = *self.faces.entry(key).or_insert(next);
        if id == next {
            self.face_data.push(FaceData { data: data.clone(), index, variations: variations.to_vec() });
        }
        (id, FaceData { data, index, variations: variations.to_vec() })
    }

    pub fn picture(&mut self, id: &MediaId, media: &Arc<Media>, fonts: &dyn rt_scene::FontSource) -> &mut Decoded {
        let key = (id.clone(), Arc::as_ptr(media) as usize);
        // Emptied within a page too: one page may hold any number of pictures.
        if self.picture_bytes > PICTURE_BYTES {
            self.pictures.clear();
            self.svg_rasters.clear();
            self.picture_bytes = 0;
        }
        let bytes = &mut self.picture_bytes;
        self.pictures.entry(key).or_insert_with(|| {
            let picture = crate::picture::decode(media, fonts);
            *bytes += match &picture {
                // The pixels and their halved copies.
                Some(Picture::Raster(r)) => r.rgba.len() * 4 / 3,
                _ => media.bytes.len(),
            };
            Decoded { _media: media.clone(), picture, levels: Vec::new() }
        })
    }

    /// Empties what has grown too large; called between pages so that one page never loses its own entries.
    pub fn trim(&mut self) {
        if self.glyph_bytes > GLYPH_BYTES || self.face_data.len() > 256 {
            self.glyphs.clear();
            self.faces.clear();
            self.face_data.clear();
            self.glyph_bytes = 0;
        }
    }

    pub fn keep_glyph(&mut self, key: GlyphKey, bitmap: Option<Arc<Bitmap>>) {
        if self.glyph_bytes > GLYPH_BYTES {
            self.glyphs.clear();
            self.glyph_bytes = 0;
        }
        self.glyph_bytes += 64 + bitmap.as_ref().map_or(0, |b| (b.width * b.height * 4) as usize);
        self.glyphs.insert(key, bitmap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::BitmapData;

    #[test]
    fn glyphs_of_a_single_page_cannot_fill_the_memory() {
        let mut cache = Cache::default();
        let big = || Some(Arc::new(Bitmap { left: 0, top: 0, width: 1024, height: 1024, data: BitmapData::Coverage(Vec::new()) }));
        for glyph in 0..100 {
            let key = GlyphKey { face: 0, glyph, size: 0, stretch: 0, bold: false, italic: false, subpixel: (0, 0), color: 0 };
            cache.keep_glyph(key, big());
            assert!(cache.glyph_bytes <= GLYPH_BYTES + (4 << 20) + 64);
        }
        assert!(cache.glyphs.len() < 100);
    }
}
