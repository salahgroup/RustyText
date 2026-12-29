//! Parsed fonts, kept between paragraphs with what is costly to work out again: coverage and shaping plans.

use harfrust::{Direction, Feature, Font, Language, Script, ShapePlan, ShaperFont, Tag};
use rt_fonts::{Face, FontMetrics, FontStore};
use rt_scene::FontSource;
use std::collections::HashMap;
use std::sync::Arc;

/// Shaping plans kept per face; a document rarely needs more than a handful.
const MAX_PLANS: usize = 64;

/// What a plan depends on.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct PlanKey<'a> {
    pub rtl: bool,
    pub script: [u8; 4],
    pub language: &'a str,
    pub features: &'a [Feature],
}

struct Plan {
    rtl: bool,
    script: [u8; 4],
    language: String,
    features: Vec<Feature>,
    plan: Arc<ShapePlan>,
}

pub(super) struct Loaded {
    pub font: Font,
    pub metrics: FontMetrics,
    /// One bit per ASCII character the face has.
    ascii: u128,
    others: HashMap<char, bool>,
    plans: Vec<Plan>,
}

impl Loaded {
    pub(super) fn has(&mut self, c: char) -> bool {
        if c.is_ascii() {
            return self.ascii & (1 << u32::from(c)) != 0;
        }
        let font = &self.font;
        *self.others.entry(c).or_insert_with(|| ShaperFont::new(font).nominal_glyph(u32::from(c)).is_some())
    }

    pub(super) fn plan(&mut self, key: PlanKey<'_>) -> Arc<ShapePlan> {
        let same = |p: &&Plan| p.rtl == key.rtl && p.script == key.script && p.language == key.language && p.features == key.features;
        if let Some(found) = self.plans.iter().find(same) {
            return found.plan.clone();
        }
        let direction = if key.rtl { Direction::RightToLeft } else { Direction::LeftToRight };
        let script = Script::from_iso15924_tag(Tag::new(&key.script));
        let language = Language::new(key.language);
        let plan = Arc::new(ShapePlan::new(&self.font, direction, script, language.as_ref(), key.features));
        if self.plans.len() >= MAX_PLANS {
            self.plans.clear();
        }
        self.plans.push(Plan {
            rtl: key.rtl,
            script: key.script,
            language: key.language.to_owned(),
            features: key.features.to_vec(),
            plan: plan.clone(),
        });
        plan
    }
}

#[derive(Default)]
pub(super) struct Faces {
    /// By font and weight: a variable font is one file for both.
    loaded: HashMap<(u32, bool), Option<Loaded>>,
}

impl Faces {
    pub(super) fn get(&mut self, store: &FontStore, face: &Face) -> Option<&mut Loaded> {
        let heavy = face.variations.iter().any(|v| v.1 > 500.0);
        self.loaded.entry((face.id.0, heavy)).or_insert_with(|| load(store, face)).as_mut()
    }
}

fn load(store: &FontStore, face: &Face) -> Option<Loaded> {
    let (bytes, index) = store.font(face.id)?;
    let data: Arc<dyn AsRef<[u8]> + Send + Sync> = bytes;
    let mut font = Font::new(harfrust::font::Blob::from(data), index)?;
    if !face.variations.is_empty() {
        let settings: Vec<(Tag, f32)> = face.variations.iter().map(|(t, v)| (Tag::new(t), *v)).collect();
        font = font.instance_builder().variations(settings).build();
    }
    let shaper = ShaperFont::new(&font);
    let ascii = (0u8..128).filter(|&c| shaper.nominal_glyph(u32::from(c)).is_some()).fold(0, |set, c| set | 1u128 << c);
    drop(shaper);
    Some(Loaded { metrics: store.metrics(face.id)?, font, ascii, others: HashMap::new(), plans: Vec::new() })
}
