//! Characters to glyph clusters: fonts with fallback, scripts, direction, break opportunities.

use super::faces::{Faces, PlanKey};
use super::input::{Input, Obj};
use harfrust::{Buffer, Direction, Feature, Language, Script, ShapeOptions, ShaperFont, Tag};
use icu_segmenter::{GraphemeClusterSegmenter, LineSegmenter, options::LineBreakOptions};
use rt_core::Length;
use rt_fonts::{Face, FaceQuery, FontMetrics, FontStore};
use std::collections::HashMap;
use std::ops::Range;
use unicode_bidi::{BidiInfo, Level};
use unicode_script::{Script as UniScript, UnicodeScript};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Text,
    Space,
    /// Refers to [`Input::objects`].
    Object(usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct ShapedGlyph {
    pub id: u16,
    /// From the left of the cluster.
    pub x: Length,
    pub y: Length,
    pub advance: Length,
}

/// The smallest piece that shaping does not cut, in reading order.
#[derive(Clone, Debug)]
pub(crate) struct Cluster {
    pub chars: Range<usize>,
    pub advance: Length,
    /// Added when the cluster ends a line: undoes its kerning against the space that follows.
    pub at_end: Length,
    pub glyphs: Range<usize>,
    pub span: usize,
    pub face: usize,
    pub level: Level,
    pub kind: Kind,
    pub break_after: bool,
}

#[derive(Default)]
pub(crate) struct Shaped {
    pub clusters: Vec<Cluster>,
    pub glyphs: Vec<ShapedGlyph>,
    pub faces: Vec<(Face, FontMetrics)>,
    pub base_rtl: bool,
}

/// Keeps parsed fonts and fallback answers between paragraphs.
#[derive(Default)]
pub(crate) struct Shaper {
    faces: Faces,
    fallbacks: HashMap<(char, u32), Option<Face>>,
    /// Kept for its memory.
    buffer: Option<Buffer>,
}

/// Consecutive characters shaped in one call.
struct Item {
    chars: Range<usize>,
    span: usize,
    face: usize,
    level: Level,
    script: UniScript,
}

impl Shaper {
    /// The face that stands in for `main` when it lacks a character; `None` when `main` will do.
    fn substitute(&mut self, store: &FontStore, c: char, query: FaceQuery<'_>, main: &Face) -> Option<Face> {
        // Spaces, joiners and marks stay with their neighbours.
        if c.is_whitespace() || c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{FE00}'..='\u{FE0F}') {
            return None;
        }
        if self.faces.get(store, main).is_none_or(|f| f.has(c)) {
            return None;
        }
        self.fallbacks.entry((c, main.id.0)).or_insert_with(|| store.fallback(c, query)).clone()
    }

    /// Glyph of a character and its advance in font units.
    pub(crate) fn glyph(&mut self, store: &FontStore, face: &Face, c: char) -> Option<(u16, f64)> {
        let font = &self.faces.get(store, face)?.font;
        let id = ShaperFont::new(font).nominal_glyph(c as u32)?;
        let advance = font.glyph_metrics().h_advance(id);
        Some((u16::try_from(id.to_u32()).ok()?, f64::from(advance)))
    }

    /// Measures of the face used by a span, even without any character.
    pub(crate) fn span_face(&mut self, store: &FontStore, span: &super::input::Span) -> Option<(Face, FontMetrics)> {
        let face = store.select(FaceQuery { family: &span.format.font, bold: span.format.bold, italic: span.format.italic })?;
        let metrics = self.faces.get(store, &face)?.metrics;
        Some((face, metrics))
    }

    pub(crate) fn shape(&mut self, store: &FontStore, input: &Input, rtl: bool) -> Shaped {
        let mut out = Shaped { base_rtl: rtl, ..Shaped::default() };
        let text: String = input.chars.iter().map(|c| c.c).collect();
        let level = if rtl { Level::rtl() } else { Level::ltr() };
        let bidi = BidiInfo::new(&text, Some(level));
        let offsets: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
        let items = self.itemize(store, input, &bidi.levels, &offsets, &mut out);
        for item in items {
            self.shape_item(store, input, &item, &mut out);
        }
        mark_breaks(&text, &offsets, input, &mut out.clusters);
        out
    }

    fn itemize(&mut self, store: &FontStore, input: &Input, levels: &[Level], offsets: &[usize], out: &mut Shaped) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        // Span, its face, and the place of that face in `out`.
        let mut main: Option<(usize, Face, Option<usize>)> = None;
        for (i, ch) in input.chars.iter().enumerate() {
            let Some(span) = input.spans.get(ch.span) else { continue };
            let query = FaceQuery { family: &span.format.font, bold: span.format.bold, italic: span.format.italic };
            if main.as_ref().is_none_or(|m| m.0 != ch.span) {
                main = store.select(query).map(|f| (ch.span, f, None));
            }
            let Some((_, base, place)) = &mut main else { continue };
            let face = match self.substitute(store, ch.c, query, base) {
                Some(other) => self.enter(store, &other, out),
                None if place.is_some() => *place,
                None => {
                    *place = self.enter(store, base, out);
                    *place
                }
            };
            let Some(face) = face else { continue };
            let level = offsets.get(i).and_then(|&at| levels.get(at)).copied().unwrap_or(Level::ltr());
            let script = ch.c.script();
            let generic = matches!(script, UniScript::Common | UniScript::Inherited);
            // Objects are never shaped with text.
            let alone = ch.obj.is_some_and(|o| !matches!(input.objects.get(o), Some(Obj::Note(_))));
            match items.last_mut() {
                Some(last)
                    if !alone
                        && last.chars.end == i
                        && last.span == ch.span
                        && last.face == face
                        && last.level == level
                        && (generic || last.script == script || matches!(last.script, UniScript::Common | UniScript::Inherited))
                        && input.chars.get(i - 1).is_some_and(|p| p.obj == ch.obj) =>
                {
                    last.chars.end = i + 1;
                    if !generic {
                        last.script = script;
                    }
                }
                _ => items.push(Item { chars: i..i + 1, span: ch.span, face, level, script }),
            }
        }
        items
    }

    /// Index of a face among those of the paragraph, added when new.
    fn enter(&mut self, store: &FontStore, face: &Face, out: &mut Shaped) -> Option<usize> {
        if let Some(n) = out.faces.iter().position(|f| f.0 == *face) {
            return Some(n);
        }
        let metrics = self.faces.get(store, face)?.metrics;
        out.faces.push((face.clone(), metrics));
        Some(out.faces.len() - 1)
    }

    fn shape_item(&mut self, store: &FontStore, input: &Input, item: &Item, out: &mut Shaped) {
        let Some((span, (face, _))) = input.spans.get(item.span).zip(out.faces.get(item.face)) else { return };
        let first = input.chars.get(item.chars.start);
        if let Some(object) = first.and_then(|c| c.obj)
            && !matches!(input.objects.get(object), Some(Obj::Note(_)))
        {
            let advance = match input.objects.get(object) {
                Some(Obj::Drawing(d)) => d.size.width.max(Length::ZERO),
                _ => Length::ZERO,
            };
            out.clusters.push(Cluster {
                chars: item.chars.clone(),
                advance,
                at_end: Length::ZERO,
                glyphs: 0..0,
                span: item.span,
                face: item.face,
                level: item.level,
                kind: Kind::Object(object),
                break_after: false,
            });
            return;
        }
        let Some(loaded) = self.faces.get(store, face) else { return };
        let chars = input.chars.get(item.chars.clone()).unwrap_or_default();
        let mut buffer = self.buffer.take().unwrap_or_default();
        buffer.clear();
        for (i, c) in chars.iter().enumerate() {
            buffer.push(u32::from(c.c), u32::try_from(i).unwrap_or(u32::MAX));
        }
        let rtl = item.level.is_rtl();
        let tag = <[u8; 4]>::try_from(item.script.short_name().as_bytes()).unwrap_or(*b"Zyyy");
        let language = span.format.language.0.as_str();
        let features = features(span);
        let plan = loaded.plan(PlanKey { rtl, script: tag, language, features: &features });
        buffer.set_direction(if rtl { Direction::RightToLeft } else { Direction::LeftToRight });
        buffer.set_script(Script::from_iso15924_tag(Tag::new(&tag)));
        buffer.set_language(Language::new(language));
        let options = ShapeOptions::new().plan(Some(&plan)).features(&features);
        if harfrust::shape(&ShaperFont::new(&loaded.font), &mut buffer, options).is_err() {
            return;
        }
        let (font, metrics) = (&loaded.font, loaded.metrics);
        let scale = span.size.0 as f64 / metrics.units_per_em;
        let stretch = span.format.scale.clamp(0.01, 10.0);
        let units = |v: i32, factor: f64| Length((f64::from(v) * scale * factor).round() as i64);
        let mut clusters: Vec<(usize, Vec<ShapedGlyph>, Length)> = Vec::new();
        for (info, pos) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
            let at = info.cluster as usize;
            if clusters.last().is_none_or(|c| c.0 != at) {
                clusters.push((at, Vec::new(), Length::ZERO));
            }
            let Some(cluster) = clusters.last_mut() else { continue };
            let advance = units(pos.x_advance, stretch);
            let id = u16::try_from(info.glyph_id).unwrap_or(0);
            cluster.1.push(ShapedGlyph { id, x: cluster.2 + units(pos.x_offset, stretch), y: -units(pos.y_offset, 1.0), advance });
            cluster.2 += advance;
        }
        self.buffer = Some(buffer);
        if rtl {
            clusters.reverse();
        }
        for n in 0..clusters.len() {
            let Some((at, glyphs, width)) = clusters.get(n) else { continue };
            let end = clusters.get(n + 1).map_or(chars.len(), |c| c.0);
            let chars_range = item.chars.start + at..item.chars.start + end.max(at + 1);
            let space = chars.get(*at).is_some_and(|c| c.c == ' ' || c.c == '\u{3000}');
            let before_space = !space && !rtl && chars.get(end).is_some_and(|c| c.c == ' ');
            let at_end = match glyphs.last() {
                Some(last) if before_space => {
                    let nominal = font.glyph_metrics().h_advance(harfrust::GlyphId::new(u32::from(last.id)));
                    Length((f64::from(nominal) * scale * stretch).round() as i64) - last.advance
                }
                _ => Length::ZERO,
            };
            let extra = if *width > Length::ZERO { span.format.spacing } else { Length::ZERO };
            let start = out.glyphs.len();
            out.glyphs.extend_from_slice(glyphs);
            out.clusters.push(Cluster {
                chars: chars_range,
                advance: *width + extra,
                at_end,
                glyphs: start..out.glyphs.len(),
                span: item.span,
                face: item.face,
                level: item.level,
                kind: if space { Kind::Space } else { Kind::Text },
                break_after: false,
            });
        }
    }
}

fn features(span: &super::input::Span) -> Vec<Feature> {
    let off = |tag: &[u8; 4]| Feature::new(Tag::new(tag), 0, ..);
    let mut out = Vec::new();
    if !span.format.kerning {
        out.push(off(b"kern"));
    }
    // Spread letters must not be joined into ligatures.
    if span.format.spacing != Length::ZERO {
        out.extend([off(b"liga"), off(b"clig")]);
    }
    out
}

/// Marks the clusters after which a line may end (Unicode line breaking).
fn mark_breaks(text: &str, offsets: &[usize], input: &Input, clusters: &mut [Cluster]) {
    let segmenter = LineSegmenter::new_auto(LineBreakOptions::default());
    let breaks: Vec<usize> = segmenter.segment_str(text).collect();
    for cluster in clusters.iter_mut() {
        let end = offsets.get(cluster.chars.end).copied().unwrap_or(text.len());
        cluster.break_after = breaks.binary_search(&end).is_ok();
        if let Kind::Object(o) = cluster.kind {
            cluster.break_after |= matches!(input.objects.get(o), Some(Obj::Tab | Obj::Drawing(_) | Obj::SoftHyphen));
        }
    }
}

/// Byte offsets inside `text` where a caret can stand.
pub(crate) fn graphemes(text: &str) -> Vec<usize> {
    GraphemeClusterSegmenter::new().segment_str(text).collect()
}
