//! Draws the layers of a COLR glyph, both versions of the table.

use crate::cache::FaceData;
use crate::canvas::{Bitmap, skia_color};
use crate::glyph::{self, Shape};
use rt_core::Color;
use skrifa::color::{Brush, ColorGlyph, ColorPainter, ColorStop, CompositeMode, Extend, Transform as FontTransform};
use skrifa::instance::Size;
use skrifa::raw::TableProvider;
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::{
    BlendMode, FillRule, GradientStop, LinearGradient, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, Shader,
    SpreadMode, SweepGradient, Transform,
};

/// Bounds on what a hostile font can ask for.
const MAX_STACK: usize = 32;
const MAX_OPERATIONS: usize = 4096;

struct Layers<'a> {
    face: &'a FaceData,
    palette: Vec<Color>,
    foreground: Color,
    /// From font units to the pixels of the picture.
    transforms: Vec<Transform>,
    clips: Vec<Option<Mask>>,
    layers: Vec<(Pixmap, BlendMode)>,
    /// Pushes refused once the bounds are reached, to keep pushes and pops matched.
    refused: (usize, usize, usize),
    operations: usize,
}

pub(super) fn render(
    face: &FaceData,
    font: &FontRef<'_>,
    colored: &ColorGlyph<'_>,
    id: GlyphId,
    shape: &Shape,
    color: Color,
    offset: (f32, f32),
) -> Option<Bitmap> {
    let location = face.location(font);
    let upem = f32::from(font.head().ok()?.units_per_em());
    if upem <= 0.0 {
        return None;
    }
    let bounds = colored.bounding_box(&location, Size::unscaled()).unwrap_or(BoundingBox {
        x_min: -0.25 * upem,
        y_min: -0.35 * upem,
        x_max: font.glyph_metrics(Size::unscaled(), &location).advance_width(id).unwrap_or(upem) + 0.25 * upem,
        y_max: 1.15 * upem,
    });
    let unit = shape.ppem / upem;
    let skew = if shape.italic { crate::ITALIC_SKEW } else { 0.0 };
    let base = Transform::from_row(unit * shape.stretch, 0.0, unit * skew, -unit, offset.0, offset.1);
    let mut corners = [
        Point::from_xy(bounds.x_min, bounds.y_min),
        Point::from_xy(bounds.x_max, bounds.y_min),
        Point::from_xy(bounds.x_max, bounds.y_max),
        Point::from_xy(bounds.x_min, bounds.y_max),
    ];
    base.map_points(&mut corners);
    let min = |f: fn(&Point) -> f32| corners.iter().map(f).fold(f32::INFINITY, f32::min);
    let max = |f: fn(&Point) -> f32| corners.iter().map(f).fold(f32::NEG_INFINITY, f32::max);
    let (pixmap, left, top) = super::surface(min(|p| p.x), min(|p| p.y), max(|p| p.x), max(|p| p.y))?;
    let palette = font
        .color_palettes()
        .get(0)
        .map(|p| p.colors().iter().map(|c| Color { r: c.red, g: c.green, b: c.blue, a: c.alpha }).collect())
        .unwrap_or_default();
    let mut layers = Layers {
        face,
        palette,
        foreground: color,
        transforms: vec![base.post_translate(-left as f32, -top as f32)],
        clips: vec![None],
        layers: vec![(pixmap, BlendMode::SourceOver)],
        refused: (0, 0, 0),
        operations: 0,
    };
    // A damaged glyph still shows the layers painted before the damage.
    let _ = colored.paint(&location, &mut layers);
    while layers.layers.len() > 1 {
        layers.pop_layer();
    }
    let (pixmap, _) = layers.layers.pop()?;
    Some(super::finish(pixmap, left, top))
}

impl Layers<'_> {
    fn transform(&self) -> Transform {
        self.transforms.last().copied().unwrap_or_default()
    }

    fn color(&self, index: u16, alpha: f32) -> Color {
        let color = if index == 0xffff {
            // The alpha of the text is applied when the picture is drawn.
            Color { a: 255, ..self.foreground }
        } else {
            self.palette.get(usize::from(index)).copied().unwrap_or(Color::BLACK)
        };
        Color { a: (f32::from(color.a) * alpha.clamp(0.0, 1.0)).round() as u8, ..color }
    }

    fn stops(&self, stops: &[ColorStop]) -> Vec<GradientStop> {
        stops.iter().take(256).map(|s| GradientStop::new(s.offset, skia_color(self.color(s.palette_index, s.alpha)))).collect()
    }

    fn shader(&self, brush: Brush<'_>) -> Option<Shader<'static>> {
        let at = |p: skrifa::raw::types::Point<f32>| Point::from_xy(p.x, p.y);
        let mode = |e: Extend| match e {
            Extend::Repeat => SpreadMode::Repeat,
            Extend::Reflect => SpreadMode::Reflect,
            _ => SpreadMode::Pad,
        };
        let transform = self.transform();
        match brush {
            Brush::Solid { palette_index, alpha } => Some(Shader::SolidColor(skia_color(self.color(palette_index, alpha)))),
            Brush::LinearGradient { p0, p1, color_stops, extend } => {
                LinearGradient::new(at(p0), at(p1), self.stops(color_stops), mode(extend), transform)
            }
            Brush::RadialGradient { c0, r0, c1, r1, color_stops, extend } => {
                RadialGradient::new(at(c0), r0, at(c1), r1, self.stops(color_stops), mode(extend), transform)
            }
            Brush::SweepGradient { c0, start_angle, end_angle, color_stops, extend } => {
                SweepGradient::new(at(c0), start_angle, end_angle, self.stops(color_stops), mode(extend), transform)
            }
        }
    }

    fn clip(&mut self, path: Option<tiny_skia::Path>) {
        if self.clips.len() >= MAX_STACK {
            self.refused.1 += 1;
            return;
        }
        self.operations += 1;
        if self.operations > MAX_OPERATIONS {
            // Nothing more is painted: only keep pushes and pops matched.
            self.clips.push(None);
            return;
        }
        let Some((pixmap, _)) = self.layers.first() else { return };
        let Some(mut mask) = Mask::new(pixmap.width(), pixmap.height()) else { return };
        if let Some(path) = path {
            mask.fill_path(&path, FillRule::Winding, true, self.transform());
        }
        if let Some(Some(outer)) = self.clips.last() {
            mask.data_mut().iter_mut().zip(outer.data()).for_each(|(m, &o)| *m = (*m).min(o));
        }
        self.clips.push(Some(mask));
    }
}

impl ColorPainter for Layers<'_> {
    fn push_transform(&mut self, t: FontTransform) {
        if self.transforms.len() >= MAX_STACK {
            self.refused.0 += 1;
            return;
        }
        let inner = Transform::from_row(t.xx, t.yx, t.xy, t.yy, t.dx, t.dy);
        self.transforms.push(self.transform().pre_concat(inner));
    }

    fn pop_transform(&mut self) {
        if self.refused.0 > 0 {
            self.refused.0 -= 1;
        } else if self.transforms.len() > 1 {
            self.transforms.pop();
        }
    }

    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        // Outlines come in pixels at this size: ask for font units.
        let upem = self.face.font().and_then(|f| f.head().ok().map(|h| f32::from(h.units_per_em()))).unwrap_or(1000.0);
        let shape = Shape { ppem: upem, stretch: 1.0, bold: false, italic: false };
        let path = u16::try_from(glyph_id.to_u32()).ok().and_then(|g| glyph::path(self.face, g, &shape));
        let upright = path.and_then(|p| p.transform(Transform::from_scale(1.0, -1.0)));
        self.clip(upright);
    }

    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        let rect = tiny_skia::Rect::from_ltrb(b.x_min, b.y_min, b.x_max, b.y_max);
        self.clip(rect.map(PathBuilder::from_rect));
    }

    fn pop_clip(&mut self) {
        if self.refused.1 > 0 {
            self.refused.1 -= 1;
        } else if self.clips.len() > 1 {
            self.clips.pop();
        }
    }

    fn fill(&mut self, brush: Brush<'_>) {
        self.operations += 1;
        if self.operations > MAX_OPERATIONS {
            return;
        }
        let Some(shader) = self.shader(brush) else { return };
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        let mask = self.clips.last().and_then(Option::as_ref);
        let Some((pixmap, _)) = self.layers.last_mut() else { return };
        let Some(all) = tiny_skia::Rect::from_xywh(0.0, 0.0, pixmap.width() as f32, pixmap.height() as f32) else { return };
        pixmap.fill_rect(all, &paint, Transform::identity(), mask);
    }

    fn push_layer(&mut self, composite_mode: CompositeMode) {
        self.operations += 1;
        let layer = self.layers.first().and_then(|(p, _)| Pixmap::new(p.width(), p.height()));
        match layer {
            Some(layer) if self.layers.len() < MAX_STACK && self.operations <= MAX_OPERATIONS => {
                self.layers.push((layer, blend(composite_mode)));
            }
            _ => self.refused.2 += 1,
        }
    }

    fn pop_layer(&mut self) {
        if self.refused.2 > 0 {
            self.refused.2 -= 1;
            return;
        }
        if self.layers.len() < 2 {
            return;
        }
        let Some((layer, mode)) = self.layers.pop() else { return };
        if let Some((below, _)) = self.layers.last_mut() {
            let paint = PixmapPaint { blend_mode: mode, ..PixmapPaint::default() };
            below.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), None);
        }
    }
}

fn blend(mode: CompositeMode) -> BlendMode {
    match mode {
        CompositeMode::Clear => BlendMode::Clear,
        CompositeMode::Src => BlendMode::Source,
        CompositeMode::Dest => BlendMode::Destination,
        CompositeMode::DestOver => BlendMode::DestinationOver,
        CompositeMode::SrcIn => BlendMode::SourceIn,
        CompositeMode::DestIn => BlendMode::DestinationIn,
        CompositeMode::SrcOut => BlendMode::SourceOut,
        CompositeMode::DestOut => BlendMode::DestinationOut,
        CompositeMode::SrcAtop => BlendMode::SourceAtop,
        CompositeMode::DestAtop => BlendMode::DestinationAtop,
        CompositeMode::Xor => BlendMode::Xor,
        CompositeMode::Plus => BlendMode::Plus,
        CompositeMode::Screen => BlendMode::Screen,
        CompositeMode::Overlay => BlendMode::Overlay,
        CompositeMode::Darken => BlendMode::Darken,
        CompositeMode::Lighten => BlendMode::Lighten,
        CompositeMode::ColorDodge => BlendMode::ColorDodge,
        CompositeMode::ColorBurn => BlendMode::ColorBurn,
        CompositeMode::HardLight => BlendMode::HardLight,
        CompositeMode::SoftLight => BlendMode::SoftLight,
        CompositeMode::Difference => BlendMode::Difference,
        CompositeMode::Exclusion => BlendMode::Exclusion,
        CompositeMode::Multiply => BlendMode::Multiply,
        CompositeMode::HslHue => BlendMode::Hue,
        CompositeMode::HslSaturation => BlendMode::Saturation,
        CompositeMode::HslColor => BlendMode::Color,
        CompositeMode::HslLuminosity => BlendMode::Luminosity,
        _ => BlendMode::SourceOver,
    }
}
