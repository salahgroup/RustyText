//! Glyphs stored as bitmaps or as SVG documents.

use crate::canvas::Bitmap;
use crate::glyph::Shape;
use crate::picture;
use resvg::usvg;
use skrifa::bitmap::{BitmapData, BitmapStrikes, Origin};
use skrifa::instance::Size;
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId};
use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};

/// The bitmap of the closest strike, resampled to the size asked.
pub(super) fn strike(font: &FontRef<'_>, id: GlyphId, shape: &Shape, offset: (f32, f32)) -> Option<Bitmap> {
    let glyph = BitmapStrikes::new(font).glyph_for_size(Size::new(shape.ppem), id)?;
    let (mut source, mut shrink) = match glyph.data {
        BitmapData::Png(png) => (premultiplied(png)?, 1.0),
        BitmapData::Bgra(bgra) => {
            let rgba = bgra.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, a]| [r, g, b, a]);
            (Pixmap::from_vec(rgba.collect(), IntSize::from_wh(glyph.width, glyph.height)?)?, 1.0)
        }
        // Black and white strikes are only met in old fonts, which also have outlines.
        BitmapData::Mask(_) => return None,
    };
    let factor = shape.ppem / glyph.ppem_y.max(1.0);
    while factor * shrink < 0.5 && source.width() > 1 && source.height() > 1 {
        source = crate::picture_draw::halve(&source)?;
        shrink *= 2.0;
    }
    let metrics = units_per_em(font)?;
    let unit = shape.ppem / metrics;
    let x = glyph.bearing_x * unit + glyph.inner_bearing_x * factor + offset.0;
    let above = glyph.bearing_y * unit + glyph.inner_bearing_y * factor;
    let (w, h) = (glyph.width as f32 * factor * shape.stretch, glyph.height as f32 * factor);
    let y = offset.1
        - match glyph.placement_origin {
            Origin::TopLeft => above,
            Origin::BottomLeft => above + h,
        };
    let (mut target, left, top) = super::surface(x, y, x + w, y + h)?;
    let transform = Transform::from_row(w / source.width() as f32, 0.0, 0.0, h / source.height() as f32, x - left as f32, y - top as f32);
    let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
    target.draw_pixmap(0, 0, source.as_ref(), &paint, transform, None);
    Some(super::finish(target, left, top))
}

fn units_per_em(font: &FontRef<'_>) -> Option<f32> {
    let upem = font.head().ok()?.units_per_em();
    (upem > 0).then(|| f32::from(upem))
}

fn premultiplied(png: &[u8]) -> Option<Pixmap> {
    let raster = picture::decode_raster(png)?;
    crate::picture_draw::pixmap(raster.rgba, raster.width, raster.height)
}

/// The `glyphN` element of the SVG table, drawn in the em square.
pub(super) fn svg(font: &FontRef<'_>, glyph: u16, shape: &Shape, offset: (f32, f32)) -> Option<Bitmap> {
    let document = font.svg().ok()?.glyph_data(GlyphId::new(u32::from(glyph))).ok()??;
    let upem = units_per_em(font)?;
    let text = picture::svg_text(document)?;
    let options = usvg::Options { default_size: usvg::Size::from_wh(upem, upem)?, ..picture::svg_options() };
    let tree = usvg::Tree::from_str(&text, &options).ok()?;
    let node = tree.node_by_id(&format!("glyph{glyph}"));
    let unit = shape.ppem / upem;
    // The glyph is drawn above the baseline, at negative y.
    let area = tiny_skia::Rect::from_ltrb(0.0, -upem, upem, upem * 0.3)?;
    let skew = if shape.italic { -crate::ITALIC_SKEW } else { 0.0 };
    let to_pen = Transform::from_row(unit * shape.stretch, 0.0, unit * skew, unit, offset.0, offset.1);
    let bounds = area.transform(to_pen)?;
    let (mut target, left, top) = super::surface(bounds.left(), bounds.top(), bounds.right(), bounds.bottom())?;
    let transform = to_pen.post_translate(-left as f32, -top as f32);
    match node {
        Some(node) => {
            // `render_node` moves the node to the origin: put it back where it was.
            let at = node.abs_layer_bounding_box()?;
            resvg::render_node(node, transform.pre_translate(at.x(), at.y()), &mut target.as_mut())?;
        }
        None => crate::picture_draw::render_svg(&tree, transform, &mut target),
    }
    Some(super::finish(target, left, top))
}
