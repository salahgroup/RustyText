//! Builds pages by hand: there is no layout engine here.
#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use harfrust::{Buffer, Font, ShapeOptions, ShaperFont, shape};
use rt_core::{Color, Length, Point, Rect, Size};
use rt_document::{Media, MediaId, Metadata};
use rt_pdf::{PdfOptions, write};
use rt_scene::{FontId, FontSource, Glyph, GlyphRun, Item, Page};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

pub struct Fonts(Vec<Arc<Vec<u8>>>);

impl FontSource for Fonts {
    fn font(&self, id: FontId) -> Option<(Arc<Vec<u8>>, u32)> {
        self.0.get(id.0 as usize).map(|f| (f.clone(), 0))
    }
    fn files(&self) -> Vec<(Arc<Vec<u8>>, u32)> {
        self.0.iter().map(|f| (f.clone(), 0)).collect()
    }
}

pub const CARLITO: FontId = FontId(0);
pub const SERIF: FontId = FontId(1);
pub const DEJAVU: FontId = FontId(2);
pub const CFF: FontId = FontId(3);
const CFF_FILE: &str = "/usr/share/fonts/opentype/urw-base35/NimbusSans-Regular.otf";

pub fn fonts() -> Fonts {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
    let mut files: Vec<_> = ["Carlito-Regular.ttf", "LiberationSerif-Regular.ttf", "DejaVuSans.ttf"]
        .iter()
        .map(|name| Arc::new(std::fs::read(assets.join(name)).unwrap()))
        .collect();
    if let Ok(cff) = std::fs::read(CFF_FILE) {
        files.push(Arc::new(cff));
    }
    Fonts(files)
}

pub fn pt(v: f64) -> Length {
    Length::pt(v)
}

pub fn at(x: f64, y: f64) -> Point {
    Point::new(pt(x), pt(y))
}

pub fn area(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(pt(x), pt(y), pt(w), pt(h))
}

/// One line of one font and direction, shaped as the layout engine would.
pub fn run(fonts: &Fonts, font: FontId, size: f64, origin: Point, text: &str) -> GlyphRun {
    let (bytes, index) = fonts.font(font).unwrap();
    let parsed = Font::new(bytes.to_vec(), index).unwrap();
    let shaper = ShaperFont::new(&parsed);
    let mut buffer = Buffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    shape(&shaper, &mut buffer, ShapeOptions::new()).unwrap();
    let unit = size / f64::from(parsed.units_per_em());
    let mut pen = 0.0;
    let glyphs = buffer
        .glyph_infos()
        .iter()
        .zip(buffer.glyph_positions())
        .map(|(info, pos)| {
            let glyph = Glyph {
                id: info.glyph_id as u16,
                x: pt(pen + f64::from(pos.x_offset) * unit),
                y: pt(-f64::from(pos.y_offset) * unit),
                advance: pt(f64::from(pos.x_advance) * unit),
                cluster: info.cluster,
            };
            pen += f64::from(pos.x_advance) * unit;
            glyph
        })
        .collect();
    GlyphRun {
        font,
        size: pt(size),
        color: Color::BLACK,
        origin,
        scale: 1.0,
        fake_bold: false,
        fake_italic: false,
        variations: Vec::new(),
        glyphs,
        text: text.into(),
    }
}

pub fn line(fonts: &Fonts, font: FontId, y: f64, text: &str) -> Item {
    Item::Glyphs(run(fonts, font, 14.0, at(40.0, y), text))
}

/// A page of 300 x 300 points.
pub fn page(items: Vec<Item>) -> Arc<Page> {
    Arc::new(Page { items, ..Page::new(Size::new(pt(300.0), pt(300.0))) })
}

pub type MediaMap = BTreeMap<MediaId, Arc<Media>>;

pub fn media(entries: &[(&str, &[u8])]) -> MediaMap {
    entries.iter().map(|(name, bytes)| (MediaId((*name).into()), Arc::new(Media { mime: String::new(), bytes: bytes.to_vec() }))).collect()
}

pub fn image(name: &str, area: Rect) -> Item {
    Item::Image { area, media: MediaId(name.into()), source: Default::default(), opacity: 1.0 }
}

pub fn export(pages: &[Arc<Page>], media: &MediaMap, archive: bool) -> Vec<u8> {
    write(pages, media, &fonts(), &Metadata::default(), &PdfOptions { archive, ..Default::default() }).unwrap()
}

/// Folder kept after the run, so that the files can be looked at.
pub fn folder() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pdf");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn save(name: &str, pdf: &[u8]) -> PathBuf {
    let path = folder().join(format!("{name}.pdf"));
    std::fs::write(&path, pdf).unwrap();
    path
}

/// Output of a poppler tool, which must not complain.
pub fn poppler(tool: &str, args: &[&str], file: &Path) -> String {
    let mut command = Command::new(tool);
    command.args(args).arg(file);
    if tool == "pdftotext" {
        command.arg("-");
    }
    let out = command.output().unwrap_or_else(|e| panic!("{tool}: {e}"));
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && errors.is_empty(), "{tool}: {errors}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The first page at one pixel per point.
pub fn render(name: &str, file: &Path) -> image::RgbImage {
    let stem = folder().join(name);
    let status = Command::new("pdftoppm").args(["-r", "72", "-png", "-singlefile"]).arg(file).arg(&stem).status().unwrap();
    assert!(status.success());
    image::open(stem.with_extension("png")).unwrap().into_rgb8()
}

/// The compressed streams of a file, as text.
pub fn streams(pdf: &[u8]) -> Vec<String> {
    use std::io::Read;
    let find = |from: usize, what: &[u8]| pdf.get(from..)?.windows(what.len()).position(|w| w == what).map(|p| p + from);
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = find(at, b"stream\n") {
        let Some(end) = find(start, b"endstream") else { break };
        let mut text = String::new();
        if flate2::read::ZlibDecoder::new(&pdf[start + 7..end]).read_to_string(&mut text).is_ok() {
            out.push(text);
        }
        at = end + 9;
    }
    out
}
