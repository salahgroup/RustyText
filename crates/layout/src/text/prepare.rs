//! Everything a paragraph needs before its lines are cut: characters, glyphs, list label, drop cap.

use super::ParaRequest;
use super::breaker::content_widths;
use super::compose::{Draft, Para, Signs, push_glyphs};
use super::input::{InChar, Input, Obj, Span};
use super::shape::{Cluster, Kind, Shaped};
use crate::context::TextEnv;
use crate::limits;
use crate::types::{CaretBox, LineBox};
use rt_core::Length;
use rt_document::{CharProps, LineSpacing, ParaFormat, Run};

/// Narrowest and widest useful widths of a paragraph, indents included.
pub(crate) fn paragraph_widths(env: &mut TextEnv<'_>, request: &ParaRequest<'_>) -> (Length, Length) {
    let (para, _) = prepare(env, request);
    let indents = para.format.indent_start + para.format.indent_end;
    let (min, max) = content_widths(&para.input, &para.shaped);
    (min + indents, max + indents + para.format.indent_first.max(Length::ZERO))
}

pub(super) fn prepare<'a>(env: &mut TextEnv<'_>, request: &ParaRequest<'a>) -> (Para<'a>, Option<DropCap>) {
    let p = request.paragraph;
    let mut format = env.doc.para_format(p);
    limits::paragraph(&mut format);
    let mut input = Input::build(env.doc, p, request.values, env.options.show_revisions, env.options.printing);
    // The gap after a list number is a tab to the text, or a fixed space; a note number has none.
    if let Some((_, label, gap)) = &request.values.label
        && input.label_chars > 0
        && *gap != crate::notes::NO_GAP
    {
        add_label_gap(&mut input, label.clone(), *gap, &format);
    }
    let drop_chars = format.drop_cap.filter(|d| d.lines > 1 && d.chars > 0).map(|d| usize::from(d.chars));
    let drop_span = drop_chars.and_then(|n| enlarge_initial(env, &mut input, n, &format));
    let mut shaped = env.shaper.shape(env.store, &input, format.right_to_left);
    if let Some((_, _, gap)) = &request.values.label {
        fix_label_gap(&mut shaped, &input, *gap);
    }
    let mark = Span::plain(env.doc.mark_format(p));
    let mark = env.shaper.span_face(env.store, &mark).map(|(face, metrics)| (mark, face, metrics));
    let signs = input.spans.iter().map(|s| signs(env, s)).collect();
    let shrink = crate::compat::shrinks_justified(env.doc);
    let pictures = input.objects.iter().any(|o| matches!(o, Obj::Drawing(_)));
    let floor = (pictures && crate::compat::docx(env.doc)).then(|| {
        let plain = Run { len: 0, style: None, props: CharProps::default() };
        Span::plain(env.doc.char_format(p, &plain))
    });
    let floor = floor.and_then(|span| env.shaper.span_face(env.store, &span).map(|(face, metrics)| (span, face, metrics)));
    let para = Para { input, shaped, format, text: &p.text, shrink, floor, mark, signs };
    let drop = drop_span.map(|(chars, distance)| drop_cap(&para, chars, distance));
    (para, drop)
}

fn add_label_gap(input: &mut Input, label: rt_document::CharFormat, gap: Length, format: &ParaFormat) {
    let span = input.span(Span::plain(label));
    let tab = gap == Length::ZERO || format.indent_first < Length::ZERO;
    input.objects.push(if tab { Obj::Tab } else { Obj::SoftHyphen });
    let object = Some(input.objects.len() - 1);
    input.chars.insert(input.label_chars, InChar { c: '\t', src: 0..0, span, obj: object });
    input.label_chars += 1;
}

/// A label gap that is not a tab is a fixed space.
fn fix_label_gap(shaped: &mut Shaped, input: &Input, gap: Length) {
    let at = input.label_chars.checked_sub(1);
    if let Some(c) = shaped.clusters.iter_mut().find(|c| Some(c.chars.start) == at)
        && let Kind::Object(o) = c.kind
        && input.objects.get(o) == Some(&Obj::SoftHyphen)
    {
        c.kind = Kind::Space;
        c.advance = gap;
        c.break_after = false;
    }
}

/// Gives the first characters their own large span; returns how many and the gap to the text.
fn enlarge_initial(env: &mut TextEnv<'_>, input: &mut Input, count: usize, format: &ParaFormat) -> Option<(usize, Length)> {
    let cap = format.drop_cap?;
    let count = (input.label_chars + count.min(32)).min(input.chars.len());
    if input.label_chars > 0 || count == 0 || input.chars.get(..count)?.iter().any(|c| c.obj.is_some()) {
        return None;
    }
    let base = input.spans.get(input.chars.first()?.span)?.clone();
    let (face, metrics) = env.shaper.span_face(env.store, &base)?;
    let line = base.size.scale((metrics.ascent + metrics.descent + metrics.line_gap) / metrics.units_per_em);
    let first = input.chars.first()?.c;
    let ink = env.store.glyph_top(face.id, first).filter(|&top| top > 0.0).unwrap_or(0.7 * metrics.units_per_em);
    let line = match format.line_spacing {
        LineSpacing::Proportional(p) => line.scale(p),
        LineSpacing::Exact(h) => h,
        LineSpacing::AtLeast(h) => h.max(line),
    };
    // As LibreOffice does, the ink of the initial reaches from the top of the paragraph to the baseline of the
    // last line it spans.
    let lines = i64::from(cap.lines.clamp(2, 10));
    let ascent = base.size.scale((metrics.ascent + metrics.line_gap) / metrics.units_per_em);
    let size = (line * (lines - 1) + ascent).scale(metrics.units_per_em / ink);
    let big = input.span(Span { size, full_size: size, ..base });
    input.chars.iter_mut().take(count).for_each(|c| c.span = big);
    Some((count, cap.distance.max(Length::ZERO)))
}

pub(super) struct DropCap {
    pub(super) chars: usize,
    pub(super) advance: Length,
    pub(super) run: Option<Draft>,
    pub(super) carets: Vec<CaretBox>,
}

fn drop_cap(para: &Para<'_>, chars: usize, distance: Length) -> DropCap {
    let clusters: Vec<&Cluster> = para.shaped.clusters.iter().take_while(|c| c.chars.start < chars).collect();
    let mut x = Length::ZERO;
    let mut run: Option<Draft> = None;
    let mut carets = Vec::new();
    for c in clusters {
        push_glyphs(para, c, x, &mut run);
        if let Some((start, end)) = para.source(c) {
            carets.push(CaretBox::new(start, end, x, x + c.advance, c.level.is_rtl()));
        }
        x += c.advance;
    }
    DropCap { chars, advance: x + distance, run, carets }
}

pub(super) fn place_drop_cap(lines: &mut [LineBox], drop: DropCap, height: usize) {
    let last = height.clamp(1, lines.len().max(1)) - 1;
    let Some(bottom) = lines.get(last).map(|l| l.top + l.baseline) else { return };
    let Some(first) = lines.first_mut() else { return };
    if let Some(mut run) = drop.run {
        let left = first.runs.first().map_or(first.home, |r| r.origin.x) - drop.advance;
        run.run.origin.x += left;
        run.run.origin.y = bottom - first.top;
        first.runs.insert(0, run.finish());
        for (i, mut caret) in drop.carets.into_iter().enumerate() {
            caret.shift(left);
            first.start = first.start.min(caret.start());
            first.carets.insert(i, caret);
        }
    }
}

fn signs(env: &mut TextEnv<'_>, span: &Span) -> Signs {
    let Some((face, metrics)) = env.shaper.span_face(env.store, span) else { return Signs::default() };
    let glyph = |env: &mut TextEnv<'_>, c: char| {
        let unit = span.size.0 as f64 / metrics.units_per_em;
        env.shaper.glyph(env.store, &face, c).map_or((0, Length::ZERO), |(id, adv)| (id, Length((adv * unit).round() as i64)))
    };
    let hyphen = glyph(env, '-');
    let leaders = ['.', '-', '_', '·'].map(|c| glyph(env, c));
    let marks = if env.options.show_marks { ['·', '→', '¶'].map(|c| glyph(env, c)) } else { Default::default() };
    Signs { face: Some((face, metrics)), hyphen, leaders, marks }
}
