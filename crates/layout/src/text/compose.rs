//! Builds the lines of a paragraph: heights, visual order, alignment, glyph runs and caret places.

use super::ParaRequest;
use super::breaker::{Breaking, LineSpec, parts};
use super::input::{Input, Obj, Span};
use super::marks::{self, Placed};
use super::prepare::{place_drop_cap, prepare};
use super::shape::{Cluster, Kind, Shaped, graphemes};
use crate::context::TextEnv;
use crate::limits;
use crate::types::{CaretBox, LineBox, ParaBox};
use rt_core::{Color, Length, Rect};
use rt_document::{Alignment, LineSpacing, ParaFormat, TabAlign, TabLeader};
use rt_fonts::{Face, FontMetrics};
use rt_scene::{Glyph, GlyphRun};
use std::sync::Arc;
use unicode_bidi::{BidiInfo, Level};

/// A glyph run being filled.
pub(super) struct Draft {
    pub(super) run: GlyphRun,
    pub(super) glyphs: Vec<Glyph>,
    pub(super) text: String,
}

impl Draft {
    pub(super) fn finish(self) -> GlyphRun {
        GlyphRun { glyphs: self.glyphs.into(), text: self.text.into(), ..self.run }
    }
}

pub(super) struct Para<'a> {
    pub(super) input: Input,
    pub(super) shaped: Shaped,
    pub(super) format: ParaFormat,
    pub(super) text: &'a str,
    /// The document follows Word, which narrows the spaces of justified text.
    pub(super) shrink: bool,
    /// Face and measures of the paragraph style in a Word document, where a line holding only pictures is at
    /// least as high as text of that style.
    pub(super) floor: Option<(Span, Face, FontMetrics)>,
    /// Face and measures of the paragraph mark, for empty lines.
    pub(super) mark: Option<(Span, Face, FontMetrics)>,
    /// Glyph and advance of the hyphen and of the tab leaders, per span.
    pub(super) signs: Vec<Signs>,
}

#[derive(Default, Clone)]
pub(super) struct Signs {
    pub(super) face: Option<(Face, FontMetrics)>,
    pub(super) hyphen: (u16, Length),
    pub(super) leaders: [(u16, Length); 4],
    pub(super) marks: [(u16, Length); 3],
}

impl Para<'_> {
    /// Ascent and descent of a cluster around the baseline of the line.
    fn extent(&self, span: &Span, metrics: &FontMetrics) -> (Length, Length, Length) {
        let unit = |size: Length, v: f64| Length((v * size.0 as f64 / metrics.units_per_em).round() as i64);
        let (ascent, descent) = (unit(span.size, metrics.ascent + metrics.line_gap), unit(span.size, metrics.descent));
        // Automatic superscript aligns the tops with the full size, subscript the bottoms.
        let raise = match span.format.position {
            rt_document::VerticalPosition::Superscript => unit(span.full_size, metrics.ascent + metrics.line_gap) - ascent,
            rt_document::VerticalPosition::Subscript => descent - unit(span.full_size, metrics.descent),
            _ => span.raise,
        };
        ((ascent + raise).max(Length::ZERO), (descent - raise).max(Length::ZERO), raise)
    }

    fn cluster_extent(&self, c: &Cluster) -> (Length, Length) {
        if let Kind::Object(o) = c.kind {
            match self.input.objects.get(o) {
                Some(Obj::Drawing(d)) => return (d.size.height.max(Length::ZERO), Length::ZERO),
                Some(Obj::Float(_)) => return (Length::ZERO, Length::ZERO),
                _ => {}
            }
        }
        let (Some(span), Some((_, metrics))) = (self.input.spans.get(c.span), self.shaped.faces.get(c.face)) else {
            return (Length::ZERO, Length::ZERO);
        };
        let (ascent, descent, _) = self.extent(span, metrics);
        (ascent, descent)
    }

    fn only_drawings(&self, clusters: &[Cluster]) -> bool {
        clusters.iter().all(|c| matches!(c.kind, Kind::Object(o) if matches!(self.input.objects.get(o), Some(Obj::Drawing(_)))))
    }

    /// Height of a line and place of its baseline, under the line spacing rule.
    fn heights(&self, clusters: &[Cluster]) -> (Length, Length) {
        let (mut ascent, mut descent) = (Length::ZERO, Length::ZERO);
        for c in clusters {
            let e = self.cluster_extent(c);
            (ascent, descent) = (ascent.max(e.0), descent.max(e.1));
        }
        if ascent + descent == Length::ZERO
            && let Some((span, _, metrics)) = &self.mark
        {
            (ascent, descent, _) = self.extent(span, metrics);
        }
        if let Some((span, _, metrics)) = &self.floor {
            let (up, down, _) = self.extent(span, metrics);
            if ascent + descent < up + down && self.only_drawings(clusters) {
                ascent = ascent.max(up);
                descent = up + down - ascent.min(up + down);
            }
        }
        let natural = twips(ascent + descent);
        match self.format.line_spacing {
            LineSpacing::Proportional(p) => {
                // LibreOffice truncates the scaled height to a whole number of twips.
                let scaled = natural.scale(p.clamp(0.06, 100.0));
                let height = Length::twips((scaled.0 + 1) / Length::PER_TWIP);
                (height, if height < natural { height.scale(0.8) } else { ascent })
            }
            LineSpacing::Exact(h) => {
                let h = h.max(Length::pt(1.0));
                (h, h.scale(0.8))
            }
            LineSpacing::AtLeast(h) if h > natural => (h, ascent + (h - natural)),
            LineSpacing::AtLeast(_) => (natural, ascent),
        }
    }

    /// Byte range of the paragraph a cluster stands for; `None` for generated text.
    pub(super) fn source(&self, c: &Cluster) -> Option<(usize, usize)> {
        let chars = self.input.chars.get(c.chars.clone())?;
        let start = chars.iter().map(|c| c.src.start).min()?;
        let end = chars.iter().map(|c| c.src.end).max()?;
        (end > start).then_some((start, end))
    }
}

/// LibreOffice keeps line heights in twips.
fn twips(v: Length) -> Length {
    Length::twips(v.to_twips())
}

pub(crate) fn layout_paragraph(env: &mut TextEnv<'_>, request: &ParaRequest<'_>) -> ParaBox {
    let (para, drop) = prepare(env, request);
    let f = &para.format;
    let hyphen_width =
        |cluster: usize| para.shaped.clusters.get(cluster).and_then(|c| para.signs.get(c.span)).map_or(Length::ZERO, |s| s.hyphen.1);
    let line_height = |cluster: usize| {
        let at = cluster.min(para.shaped.clusters.len());
        let one = para.shaped.clusters.get(at..(at + 1).min(para.shaped.clusters.len())).unwrap_or_default();
        para.heights(one).0
    };
    let breaking = Breaking {
        input: &para.input,
        shaped: &para.shaped,
        format: f,
        width: request.width,
        default_tab: limits::size(env.doc.settings.default_tab),
        hyphen_width: &hyphen_width,
        hyphenator: env.hyphenator,
        drop: drop.as_ref().map_or((0, Length::ZERO), |d| (d.chars, d.advance)),
        slots: request.slots,
        shrink: para.shrink,
    };
    let specs = breaking.lines(&line_height);
    let mut lines = Vec::with_capacity(specs.len());
    let mut top = Length::ZERO;
    let mut row = Length::ZERO;
    let mut offset = 0;
    for spec in &specs {
        let mut line = compose(&para, spec, env.options.show_marks, offset);
        if !spec.beside {
            top += spec.slot.skip;
            row = top;
        }
        line.top = row;
        top = top.max(row + line.height);
        offset = line.end;
        lines.push(line);
    }
    if let Some(drop) = drop {
        place_drop_cap(&mut lines, drop, request.paragraph.props.drop_cap.or(f.drop_cap).map_or(1, |d| usize::from(d.lines)));
    }
    // The box of borders and background reaches the indents.
    let mut outer = env.doc.para_format(request.paragraph);
    limits::paragraph(&mut outer);
    let (left_indent, right_indent) =
        if outer.right_to_left { (outer.indent_end, outer.indent_start) } else { (outer.indent_start, outer.indent_end) };
    ParaBox {
        lines,
        collapse: crate::compat::collapses_spacing(env.doc),
        space_before: f.space_before.max(Length::ZERO),
        space_after: f.space_after.max(Length::ZERO),
        contextual: f.contextual_spacing,
        style: request.paragraph.style.clone(),
        keep_next: f.keep_with_next,
        keep_together: f.keep_together,
        orphans: usize::from(f.orphans),
        widows: usize::from(f.widows),
        break_before: f.page_break_before,
        borders: f.borders,
        shading: f.shading,
        left: left_indent + f.indent_first.min(Length::ZERO),
        right: request.width - right_indent,
        heading: (f.outline_level > 0).then(|| (f.outline_level, para.text.replace(rt_document::OBJECT, ""))),
    }
}

/// Appends the glyphs of a cluster drawn at `x` to the run being built.
pub(super) fn push_glyphs(para: &Para<'_>, c: &Cluster, x: Length, run: &mut Option<Draft>) {
    let (Some(span), Some((face, _))) = (para.input.spans.get(c.span), para.shaped.faces.get(c.face)) else { return };
    let glyphs = para.shaped.glyphs.get(c.glyphs.clone()).unwrap_or_default();
    if glyphs.is_empty() {
        return;
    }
    let run = run.get_or_insert_with(|| new_run(span, face, x));
    let cluster = u32::try_from(run.text.len()).unwrap_or(u32::MAX);
    run.text.extend(para.input.chars.get(c.chars.clone()).unwrap_or_default().iter().map(|c| c.c));
    let left = x - run.run.origin.x;
    run.glyphs.extend(glyphs.iter().map(|g| Glyph { id: g.id, x: left + g.x, y: g.y, advance: g.advance, cluster }));
}

fn new_run(span: &Span, face: &Face, x: Length) -> Draft {
    Draft {
        run: GlyphRun {
            font: face.id,
            size: span.size,
            color: span.color(),
            origin: rt_core::Point::new(x, Length::ZERO),
            scale: span.format.scale,
            fake_bold: face.fake_bold,
            fake_italic: face.fake_italic,
            variations: face.variations.clone(),
            glyphs: Arc::default(),
            text: Arc::default(),
        },
        glyphs: Vec::new(),
        text: String::new(),
    }
}

fn single_glyph(para: &Para<'_>, span: usize, glyph: (u16, Length), x: Length, c: char) -> Option<Draft> {
    let (face, _) = para.signs.get(span)?.face.as_ref()?;
    let mut run = new_run(para.input.spans.get(span)?, face, x);
    run.glyphs.push(Glyph { id: glyph.0, x: Length::ZERO, y: Length::ZERO, advance: glyph.1, cluster: 0 });
    run.text.push(c);
    Some(run)
}

/// Clusters of a line in the order they appear from left to right (rule L2 of the bidirectional algorithm).
fn visual_order(clusters: &[Cluster], trailing: usize, base: Level) -> Vec<usize> {
    let levels: Vec<Level> =
        clusters.iter().enumerate().map(|(i, c)| if i + trailing >= clusters.len() { base } else { c.level }).collect();
    BidiInfo::reorder_visual(&levels)
}

fn compose(para: &Para<'_>, spec: &LineSpec, show_marks: bool, previous_end: usize) -> LineBox {
    let f = &para.format;
    let clusters = para.shaped.clusters.get(spec.clusters.clone()).unwrap_or_default();
    let (height, baseline) = para.heights(clusters);
    let overhang = match para.format.line_spacing {
        LineSpacing::Proportional(p) if p > 1.0 => height - height.scale(1.0 / p.min(100.0)),
        _ => Length::ZERO,
    };
    let mut line = LineBox { height, overhang, baseline, after: spec.after, ..LineBox::default() };
    let tab = |i: usize| {
        let at = spec.tabs.binary_search_by_key(&(spec.clusters.start + i), |t| t.cluster).ok()?;
        spec.tabs.get(at)
    };
    let is_break = |c: &Cluster| matches!(c.kind, Kind::Object(o) if matches!(para.input.objects.get(o), Some(Obj::LineBreak | Obj::PageBreak | Obj::ColumnBreak)));
    let trailing = clusters.iter().rev().take_while(|c| c.kind == Kind::Space || is_break(c)).count();
    let mut widths: Vec<Length> = clusters.iter().enumerate().map(|(i, c)| tab(i).map_or(c.advance, |t| t.width)).collect();
    if let Some(last) = (clusters.len() - trailing).checked_sub(1)
        && let (Some(width), Some(c)) = (widths.get_mut(last), clusters.get(last))
    {
        *width += c.at_end;
    }
    let hyphen = spec.hyphen.then(|| clusters.last().and_then(|c| Some((c.span, para.signs.get(c.span)?.hyphen)))).flatten();
    let content: Length = widths.iter().take(clusters.len() - trailing).copied().sum();
    let content = content + hyphen.map_or(Length::ZERO, |h| h.1.1);
    let mut free = spec.room - content;
    justify(para, spec, clusters, trailing, &mut widths, &mut free);
    let start_side = match f.alignment {
        Alignment::Center => free / 2,
        Alignment::End if !f.right_to_left => free,
        Alignment::End => Length::ZERO,
        _ if f.right_to_left => free,
        _ => Length::ZERO,
    };
    let base = if para.shaped.base_rtl { Level::rtl() } else { Level::ltr() };
    let order = visual_order(clusters, trailing, base);
    let hanging: Length = widths.iter().skip(clusters.len() - trailing).copied().sum();
    let mut x = spec.origin + start_side - if f.right_to_left { hanging } else { Length::ZERO };
    line.home = x + if f.right_to_left { hanging } else { Length::ZERO };

    let mut run: Option<Draft> = None;
    let mut key = None;
    let mut placed = Vec::with_capacity(clusters.len());
    for &i in &order {
        let (Some(c), Some(&width)) = (clusters.get(i), widths.get(i)) else { continue };
        let (Some(span), Some((_, metrics))) = (para.input.spans.get(c.span), para.shaped.faces.get(c.face)) else { continue };
        let (_, _, raise) = para.extent(span, metrics);
        if key != Some((c.span, c.face)) || tab(i).is_some() {
            flush(&mut line, &mut run);
            key = Some((c.span, c.face));
        }
        push_glyphs(para, c, x, &mut run);
        if let Some(r) = &mut run {
            r.run.origin.y = baseline - raise;
        }
        if let Some(t) = tab(i) {
            fill_tab(para, &mut line, c.span, t.leader, x, width);
        }
        object(para, c, x, &mut line);
        caret(para, c, x, width, &mut line);
        if show_marks && c.kind == Kind::Space {
            mark_glyph(para, &mut line, c.span, 0, x, '·');
        } else if show_marks && tab(i).is_some() {
            mark_glyph(para, &mut line, c.span, 1, x, '→');
        }
        let marked = i < clusters.len() - trailing && c.chars.start >= para.input.label_chars;
        placed.push(Placed { span, metrics: *metrics, left: x, width, space: c.kind == Kind::Space, marked });
        x += width;
    }
    flush(&mut line, &mut run);
    if let Some((span, glyph)) = hyphen
        && let Some(mut sign) = single_glyph(para, span, glyph, x - hanging, '-')
    {
        sign.run.origin.y = baseline;
        line.runs.push(sign.finish());
    }
    if show_marks
        && spec.last
        && let Some(last) = clusters.last()
    {
        mark_glyph(para, &mut line, last.span, 2, x, '¶');
    }
    bar_tabs(para, spec, &mut line);
    marks::decorate(&mut line, &placed);
    bounds(para, clusters, previous_end, &mut line);
    line
}

fn flush(line: &mut LineBox, run: &mut Option<Draft>) {
    line.runs.extend(run.take().filter(|r| !r.glyphs.is_empty()).map(Draft::finish));
}

fn justify(para: &Para<'_>, spec: &LineSpec, clusters: &[Cluster], trailing: usize, widths: &mut [Length], free: &mut Length) {
    let alignment = para.format.alignment;
    // A line the breaker let overflow has its spaces narrowed, wherever it is.
    let shrunk = para.shrink && alignment == Alignment::Justify && *free < Length::ZERO;
    let wanted = alignment == Alignment::Distribute || (alignment == Alignment::Justify && !spec.last && spec.after.is_none());
    if !shrunk && (!wanted || *free <= Length::ZERO) {
        return;
    }
    let body = clusters.len() - trailing;
    let from = spec.tabs.last().map_or(0, |t| t.cluster + 1 - spec.clusters.start);
    let mut targets: Vec<usize> = (from..body).filter(|&i| clusters.get(i).is_some_and(|c| c.kind == Kind::Space)).collect();
    if targets.is_empty() && alignment == Alignment::Distribute {
        targets = (from..body.saturating_sub(1)).collect();
    }
    let Ok(count) = i64::try_from(targets.len()) else { return };
    if count == 0 {
        return;
    }
    for i in targets {
        if let Some(w) = widths.get_mut(i) {
            // Whole twips, rounded down: the line never ends past its margin when narrowed.
            *w += Length::twips((*free / count).0.div_euclid(Length::PER_TWIP));
        }
    }
    *free = Length::ZERO;
}

fn object(para: &Para<'_>, c: &Cluster, x: Length, line: &mut LineBox) {
    let first = para.input.chars.get(c.chars.start);
    let Some(object) = first.and_then(|c| c.obj) else { return };
    match para.input.objects.get(object) {
        Some(Obj::Drawing(d)) => {
            let area = Rect::new(x, line.baseline - d.size.height, d.size.width, d.size.height);
            line.inline_drawings.push((area, Arc::clone(d)));
        }
        Some(Obj::Float(d)) => line.anchored.push((x, Arc::clone(d))),
        Some(Obj::Note(id)) if !line.notes.contains(id) => line.notes.push(*id),
        _ => {}
    }
}

fn caret(para: &Para<'_>, c: &Cluster, x: Length, width: Length, line: &mut LineBox) {
    let Some((start, end)) = para.source(c) else { return };
    let rtl = c.level.is_rtl();
    let text = para.text.get(start..end).unwrap_or_default();
    // Only a ligature, several characters in one cluster, can hold more than one place.
    let inside = if c.chars.len() > 1 { parts(text) } else { 1 };
    // One generated cluster per character of a field: the field is a single place.
    let count = if c.glyphs.len() < inside { inside } else { 1 };
    let bounds = if count > 1 { graphemes(text) } else { Vec::new() };
    for n in 0..count {
        let visual = if rtl { count - 1 - n } else { n };
        let (from, to) = if count == 1 {
            (start, end)
        } else {
            (start + bounds.get(visual).copied().unwrap_or(0), start + bounds.get(visual + 1).copied().unwrap_or(text.len()))
        };
        let left = x + width * n as i64 / count as i64;
        let right = x + width * (n as i64 + 1) / count as i64;
        match line.carets.last_mut() {
            Some(last) if last.start() == from && last.end() == to => last.widen_to(right),
            _ => line.carets.push(CaretBox::new(from, to, left, right, rtl)),
        }
    }
}

fn fill_tab(para: &Para<'_>, line: &mut LineBox, span: usize, leader: TabLeader, x: Length, width: Length) {
    let index = match leader {
        TabLeader::None => return,
        TabLeader::Dots => 0,
        TabLeader::Dashes => 1,
        TabLeader::Line => 2,
        TabLeader::MiddleDots => 3,
    };
    let Some(&glyph) = para.signs.get(span).and_then(|s| s.leaders.get(index)) else { return };
    if glyph.1 <= Length::ZERO {
        return;
    }
    // As LibreOffice does: whole dots from the text on, what is left staying before the next text; dashes and
    // underscores are rounded up and drawn closer, so that the line has no break.
    let whole = width.0 / glyph.1.0;
    let fill = matches!(leader, TabLeader::Dashes | TabLeader::Line) && whole > 0;
    let count = if fill { (width.0 + glyph.1.0 - 1) / glyph.1.0 } else { whole }.min(2000);
    let step = if fill { width / count } else { glyph.1 };
    let sign = ['.', '-', '_', '·'].get(index).copied().unwrap_or('.');
    let Some(mut run) = single_glyph(para, span, glyph, x, sign) else { return };
    let one = run.glyphs.first().copied();
    run.glyphs = (0..count).filter_map(|n| one.map(|g| Glyph { x: step * n, cluster: n as u32, ..g })).collect();
    run.text = std::iter::repeat_n(sign, run.glyphs.len()).collect();
    // Every leader character is one byte except the middle dot.
    run.glyphs.iter_mut().for_each(|g| g.cluster *= sign.len_utf8() as u32);
    run.run.origin.y = line.baseline;
    if !run.glyphs.is_empty() {
        line.runs.push(run.finish());
    }
}

fn mark_glyph(para: &Para<'_>, line: &mut LineBox, span: usize, which: usize, x: Length, sign: char) {
    let Some(&glyph) = para.signs.get(span).and_then(|s| s.marks.get(which)) else { return };
    if let Some(mut run) = single_glyph(para, span, glyph, x, sign) {
        run.run.color = Color::rgb(0x40, 0x80, 0xc0);
        run.run.origin.y = line.baseline;
        line.runs.push(run.finish());
    }
}

fn bar_tabs(para: &Para<'_>, spec: &LineSpec, line: &mut LineBox) {
    for stop in para.format.tabs.iter().filter(|t| t.align == TabAlign::Bar) {
        let x = spec.slot.left + para.format.indent_start + stop.position;
        let area = Rect::new(x, Length::ZERO, Length::pt(0.5), line.height);
        line.decos.push(crate::types::Deco { area, color: Color::BLACK, behind: false });
    }
}

/// Byte range of the paragraph covered by the line.
fn bounds(para: &Para<'_>, clusters: &[Cluster], previous_end: usize, line: &mut LineBox) {
    let sources = clusters.iter().filter_map(|c| para.source(c));
    let start = sources.clone().map(|s| s.0).min().unwrap_or(previous_end);
    let end = sources.map(|s| s.1).max().unwrap_or(start);
    (line.start, line.end) = (start, end);
}
