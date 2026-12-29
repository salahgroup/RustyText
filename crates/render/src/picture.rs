//! Reads an embedded picture, with limits: a damaged or hostile one gives `None` and is shown as a grey frame.

use image::{ImageFormat, ImageReader, Limits};
use resvg::usvg;
use rt_document::Media;
use rt_scene::FontSource;
use std::borrow::Cow;
use std::io::{Cursor, Read};
use std::sync::Arc;

mod svg_guard;

const MAX_FILE: usize = 64 << 20;
const MAX_PICTURE_PIXELS: u64 = 40_000_000;
const MAX_SIDE: u32 = 30_000;
const MAX_SVG: u64 = 8 << 20;

/// Decoded picture, straight RGBA.
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Format found in the bytes, whatever the declared type says.
    pub format: ImageFormat,
    pub cmyk: bool,
}

/// A picture that can be drawn.
pub enum Picture {
    Raster(Raster),
    Svg(Arc<usvg::Tree>),
}

/// The type is found from the content: files often declare the wrong one. `fonts` serve the text of SVG.
pub fn decode(media: &Media, fonts: &dyn FontSource) -> Option<Picture> {
    let bytes = media.bytes.as_slice();
    if bytes.len() > MAX_FILE {
        return None;
    }
    // A decoder that panics on a hostile file must not take the program with it.
    let attempt = || match image::guess_format(bytes) {
        Ok(_) => decode_raster(bytes).map(Picture::Raster),
        Err(_) => {
            let converted = metafile_svg(bytes);
            decode_svg(converted.as_deref().unwrap_or(bytes), fonts).map(|tree| Picture::Svg(Arc::new(tree)))
        }
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(attempt)).ok().flatten()
}

fn dimensions_allowed(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width <= MAX_SIDE && height <= MAX_SIDE && u64::from(width) * u64::from(height) <= MAX_PICTURE_PIXELS
}

fn reader(bytes: &[u8]) -> Option<ImageReader<Cursor<&[u8]>>> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_PICTURE_PIXELS * 8);
    reader.limits(limits);
    Some(reader)
}

pub(crate) fn decode_raster(bytes: &[u8]) -> Option<Raster> {
    let format = image::guess_format(bytes).ok()?;
    let (width, height) = reader(bytes)?.into_dimensions().ok()?;
    if !dimensions_allowed(width, height) {
        return None;
    }
    let decoder = reader(bytes)?.into_decoder().ok()?;
    let cmyk = image::ImageDecoder::original_color_type(&decoder) == image::ExtendedColorType::Cmyk8;
    let image = image::DynamicImage::from_decoder(decoder).ok()?;
    Some(Raster { width: image.width(), height: image.height(), rgba: image.into_rgba8().into_raw(), format, cmyk })
}

/// Windows metafiles, which older files hold, turned into SVG.
fn metafile_svg(bytes: &[u8]) -> Option<Vec<u8>> {
    let placeable = bytes.starts_with(&[0xd7, 0xcd, 0xc6, 0x9a]);
    let plain = matches!(bytes, [1 | 2, 0, 9, 0, ..]);
    let enhanced = bytes.starts_with(&[1, 0, 0, 0]) && bytes.get(40..44) == Some(b" EMF");
    if !(placeable || plain || enhanced) {
        return None;
    }
    metafile::to_svg(bytes, metafile::RenderOptions::default()).ok().map(|r| r.svg.into_bytes())
}

/// Text of an SVG file, decompressed within bounds and checked against runaway structures.
pub(crate) fn svg_text(bytes: &[u8]) -> Option<Cow<'_, str>> {
    let text = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = String::new();
        flate2::read::GzDecoder::new(bytes).take(MAX_SVG + 1).read_to_string(&mut out).ok()?;
        Cow::Owned(out)
    } else {
        Cow::Borrowed(std::str::from_utf8(bytes).ok()?)
    };
    (text.len() as u64 <= MAX_SVG && svg_guard::is_reasonable(&text)).then_some(text)
}

/// Options that never read a file and only embed bitmaps of bounded size.
pub(crate) fn svg_options() -> usvg::Options<'static> {
    usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(|_, data, _| {
                let raster = decode_raster(&data)?;
                match raster.format {
                    ImageFormat::Png => Some(usvg::ImageKind::PNG(data)),
                    ImageFormat::Jpeg => Some(usvg::ImageKind::JPEG(data)),
                    ImageFormat::Gif => Some(usvg::ImageKind::GIF(data)),
                    ImageFormat::WebP => Some(usvg::ImageKind::WEBP(data)),
                    _ => None,
                }
            }),
        },
        ..usvg::Options::default()
    }
}

fn decode_svg(bytes: &[u8], fonts: &dyn FontSource) -> Option<usvg::Tree> {
    let text = svg_text(bytes)?;
    let mut options = svg_options();
    if text.contains("<text") {
        let database = options.fontdb_mut();
        // A collection is one file for several faces: load it once.
        let mut files: Vec<_> = fonts.files().into_iter().map(|f| f.0).collect();
        files.dedup_by(|a, b| Arc::ptr_eq(a, b));
        for data in files {
            database.load_font_source(usvg::fontdb::Source::Binary(data));
        }
        let family = database.faces().next().and_then(|f| f.families.first().map(|f| f.0.clone()));
        if let Some(family) = family {
            database.set_serif_family(family.clone());
            database.set_sans_serif_family(family.clone());
            database.set_monospace_family(family.clone());
            options.font_family = family;
        }
    }
    let tree = usvg::Tree::from_str(&text, &options).ok()?;
    dimensions_allowed(tree.size().width().ceil() as u32, tree.size().height().ceil() as u32).then_some(tree)
}
