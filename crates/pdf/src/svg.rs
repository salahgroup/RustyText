//! SVG pictures, kept as drawings. They never reach files or the network.

use crate::raster::{self, Budget};
use flate2::read::GzDecoder;
use krilla::Document;
use krilla::geom::{Size, Transform};
use krilla::graphic::Graphic;
use krilla::page::PageSettings;
use krilla::surface::Surface;
use krilla_svg::{SurfaceExt, SvgSettings};
use rt_scene::{FontId, FontSource};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;
use usvg::{ImageHrefResolver, ImageKind, Node, Options, Tree, fontdb};

const MAX_BYTES: u64 = 16 << 20;
/// usvg and krilla-svg recurse once per level.
const MAX_DEPTH: usize = 64;
const MAX_NODES: usize = 100_000;
/// Pixels that the filters of one picture may produce.
const MAX_FILTER_PIXELS: f32 = 16_000_000.0;
/// Fonts asked to the store for the text of pictures.
const MAX_FONTS: u32 = 512;
/// Decoded bytes of the pictures inside one SVG.
const MAX_INNER_BYTES: u64 = 256 << 20;

pub fn looks_like(mime: &str, bytes: &[u8]) -> bool {
    let start = bytes.get(..256).unwrap_or(bytes);
    let text = start.trim_ascii_start();
    mime.starts_with("image/svg") || bytes.starts_with(&[0x1f, 0x8b]) || text.starts_with(b"<?xml") || text.starts_with(b"<svg")
}

pub struct Svg {
    tree: Tree,
    /// Pixels of the filtered parts, at one unit per point.
    filtered: f32,
    /// What was already written, by size of rendering, so that a repeated picture is stored once.
    written: RefCell<HashMap<(u32, u32), Graphic>>,
}

impl Svg {
    pub fn draw(&self, surface: &mut Surface, size: Size) {
        // Only filters, which become bitmaps, depend on the size shown.
        let natural = Size::from_wh(self.tree.size().width(), self.tree.size().height());
        let rendered = natural.filter(|_| self.filtered == 0.0).unwrap_or(size);
        let key = (rendered.width().to_bits(), rendered.height().to_bits());
        let graphic = self
            .written
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let mut stream = surface.stream_builder();
                let mut inner = stream.surface();
                self.render(&mut inner, rendered);
                inner.finish();
                Graphic::new(stream.finish(), false)
            })
            .clone();
        surface.push_transform(&Transform::from_scale(size.width() / rendered.width(), size.height() / rendered.height()));
        surface.draw_graphic(graphic);
        surface.pop();
    }

    fn render(&self, surface: &mut Surface, size: Size) {
        let output = (size.width() / self.tree.size().width()).max(size.height() / self.tree.size().height());
        // Filters become bitmaps: their sharpness is what the budget of pixels allows.
        let scale = (MAX_FILTER_PIXELS / self.filtered.max(1.0)).sqrt() / output.max(0.001);
        let settings = SvgSettings { embed_text: true, filter_scale: scale.min(2.0) };
        surface.draw_svg(&self.tree, size, settings);
    }
}

pub struct Loader<'a> {
    fonts: &'a dyn FontSource,
    pub archive: bool,
    database: Option<Arc<fontdb::Database>>,
}

impl<'a> Loader<'a> {
    pub fn new(fonts: &'a dyn FontSource, archive: bool) -> Self {
        Self { fonts, archive, database: None }
    }

    pub fn load(&mut self, bytes: &[u8]) -> Option<Svg> {
        let text = expand(bytes)?;
        if !is_shallow(&text) {
            return None;
        }
        let archive = self.archive;
        let mut options = Options {
            font_family: "Liberation Serif".into(),
            image_href_resolver: ImageHrefResolver {
                resolve_data: Box::new(move |_, data, _| inner_image(data, archive)),
                // The default would read any file of the machine.
                resolve_string: Box::new(|_, _| None),
            },
            ..Options::default()
        };
        if text.windows(5).any(|w| w == b"<text") {
            options.fontdb = self.database();
        }
        let tree = Tree::from_data(&text, &options).ok()?;
        let filtered = filtered_pixels(&tree)?;
        let svg = Svg { tree, filtered, written: RefCell::default() };
        self.try_out(&svg).then_some(svg)
    }

    /// Writes the picture alone: what PDF/A or krilla refuses must not fail the whole export.
    fn try_out(&self, svg: &Svg) -> bool {
        let Ok(settings) = crate::settings(self.archive) else { return false };
        let mut document = Document::new_with(settings);
        document.set_metadata(crate::meta::metadata(&Default::default(), None));
        let Some(page) = PageSettings::from_wh(100.0, 100.0) else { return false };
        let Some(size) = Size::from_wh(100.0, 100.0) else { return false };
        let mut page = document.start_page_with(page);
        let mut surface = page.surface();
        svg.render(&mut surface, size);
        surface.finish();
        page.finish();
        document.finish().is_ok()
    }

    /// The fonts of the scene, numbered from zero in the store.
    fn database(&mut self) -> Arc<fontdb::Database> {
        let fonts = self.fonts;
        self.database
            .get_or_insert_with(|| {
                let mut database = fontdb::Database::new();
                for (bytes, _) in (0..MAX_FONTS).map_while(|i| fonts.font(FontId(i))) {
                    database.load_font_source(fontdb::Source::Binary(bytes));
                }
                database.set_serif_family("Liberation Serif");
                database.set_sans_serif_family("Liberation Sans");
                database.set_monospace_family("Liberation Mono");
                Arc::new(database)
            })
            .clone()
    }
}

/// Unpacks a compressed SVG, within limits.
fn expand(bytes: &[u8]) -> Option<Cow<'_, [u8]>> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return (bytes.len() as u64 <= MAX_BYTES).then_some(Cow::Borrowed(bytes));
    }
    let mut out = Vec::new();
    GzDecoder::new(bytes).take(MAX_BYTES + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= MAX_BYTES).then_some(Cow::Owned(out))
}

/// Bounds the nesting before any recursive parser runs. Entity definitions could hide any depth.
fn is_shallow(text: &[u8]) -> bool {
    if text.windows(8).any(|w| w == b"<!ENTITY") {
        return false;
    }
    let mut depth = 0usize;
    let mut rest = text;
    while let Some(at) = rest.iter().position(|b| *b == b'<') {
        rest = &rest[at..];
        let skip = [(&b"<!--"[..], &b"-->"[..]), (b"<![CDATA[", b"]]>")].into_iter().find(|(open, _)| rest.starts_with(open));
        if let Some((open, close)) = skip {
            let Some(end) = rest.windows(close.len()).skip(open.len()).position(|w| w == close) else { return false };
            rest = &rest[open.len() + end + close.len()..];
            continue;
        }
        let Some(end) = tag_end(rest) else { return false };
        match rest.get(1) {
            Some(b'/') => depth = depth.saturating_sub(1),
            Some(b'!' | b'?') => {}
            _ if rest.get(end - 1) == Some(&b'/') => {}
            _ => depth += 1,
        }
        if depth > MAX_DEPTH {
            return false;
        }
        rest = &rest[end + 1..];
    }
    true
}

/// Position of the `>` closing the tag that starts `text`, outside quotes.
fn tag_end(text: &[u8]) -> Option<usize> {
    let mut quote = None;
    text.iter().position(|&b| match quote {
        Some(q) => {
            if b == q {
                quote = None;
            }
            false
        }
        None => {
            if b == b'"' || b == b'\'' {
                quote = Some(b);
            }
            b == b'>'
        }
    })
}

/// A picture inside an SVG, checked like any other. SVG inside SVG is not followed.
fn inner_image(data: Arc<Vec<u8>>, archive: bool) -> Option<ImageKind> {
    use image::ImageFormat::{Gif, Jpeg, Png, WebP};
    let format = image::guess_format(&data).ok()?;
    raster::load(&data, archive, &mut Budget(MAX_INNER_BYTES))?;
    match format {
        Png => Some(ImageKind::PNG(data)),
        Jpeg => Some(ImageKind::JPEG(data)),
        Gif => Some(ImageKind::GIF(data)),
        WebP => Some(ImageKind::WEBP(data)),
        _ => None,
    }
}

/// Size of the bitmaps the filters will need, walking the tree without recursion; `None` when the tree is too big.
fn filtered_pixels(tree: &Tree) -> Option<f32> {
    let mut pending: Vec<(&usvg::Group, usize)> = vec![(tree.root(), 0)];
    let (mut pixels, mut nodes) = (0.0f32, 0usize);
    while let Some((group, depth)) = pending.pop() {
        nodes += group.children().len();
        if nodes > MAX_NODES || depth > MAX_DEPTH {
            return None;
        }
        if !group.filters().is_empty() {
            let area = group.abs_layer_bounding_box();
            pixels += area.width() * area.height();
        }
        for child in group.children() {
            if let Node::Group(child) = child {
                pending.push((child, depth + 1));
            }
        }
    }
    // Even at a tenth of a pixel per unit it must fit.
    (pixels.is_finite() && pixels <= MAX_FILTER_PIXELS * 100.0).then_some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nesting_is_bounded_before_parsing() {
        let nested = |n| format!("<svg>{}{}</svg>", "<g a='>'>".repeat(n), "</g>".repeat(n));
        assert!(is_shallow(nested(10).as_bytes()));
        assert!(!is_shallow(nested(1000).as_bytes()));
        assert!(is_shallow(format!("<svg><!-- {} --><![CDATA[<a><a>]]></svg>", "<g>".repeat(100)).as_bytes()));
        assert!(!is_shallow(b"<!DOCTYPE s [<!ENTITY a \"<g>\">]><svg/>"));
        assert!(!is_shallow(b"<svg"));
    }

    #[test]
    fn compressed_pictures_are_bounded() {
        let pack = |data: &[u8]| {
            let mut out = Vec::new();
            let _ = flate2::read::GzEncoder::new(data, flate2::Compression::fast()).read_to_end(&mut out);
            out
        };
        assert_eq!(expand(&pack(b"<svg/>")).as_deref(), Some(&b"<svg/>"[..]));
        assert_eq!(expand(&pack(&vec![b' '; MAX_BYTES as usize + 1])), None);
    }
}
