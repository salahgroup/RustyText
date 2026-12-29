//! Builds pages by hand with the bundled fonts: the layout engine is written elsewhere.

#![allow(dead_code)]

use image::ImageFormat;
use rt_core::{Color, Length, Point, Rect, Size};
use rt_document::{Media, MediaId};
use rt_scene::{FontId, FontSource, Glyph, GlyphRun, Insets01, Item, Link, LinkTarget, Page, PathStep, Stroke};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;

pub const SERIF: FontId = FontId(0);
pub const SANS: FontId = FontId(1);
pub const CARLITO: FontId = FontId(2);
pub const MONO: FontId = FontId(3);
pub const DEJAVU: FontId = FontId(4);
pub const EMOJI: FontId = FontId(5);

pub struct Fonts(pub Vec<Arc<Vec<u8>>>);

impl FontSource for Fonts {
    fn font(&self, id: FontId) -> Option<(Arc<Vec<u8>>, u32)> {
        self.0.get(id.0 as usize).map(|f| (f.clone(), 0))
    }
    fn files(&self) -> Vec<(Arc<Vec<u8>>, u32)> {
        self.0.iter().map(|f| (f.clone(), 0)).collect()
    }
}

/// The bundled fonts, and the emoji font of the system when there is one.
pub fn fonts() -> Fonts {
    let asset = |name: &str| {
        let path = format!("{}/../../assets/fonts/{name}.ttf", env!("CARGO_MANIFEST_DIR"));
        Arc::new(std::fs::read(path).expect("bundled font"))
    };
    let mut files: Vec<_> =
        ["LiberationSerif-Regular", "LiberationSans-Regular", "Carlito-Regular", "LiberationMono-Regular", "DejaVuSans"].map(asset).into();
    if let Ok(emoji) = std::fs::read("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf") {
        files.push(Arc::new(emoji));
    }
    Fonts(files)
}

pub fn pt(v: f64) -> Length {
    Length::pt(v)
}

pub fn at(x: f64, y: f64) -> Point {
    Point::new(pt(x), pt(y))
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(pt(x), pt(y), pt(w), pt(h))
}

/// Shapes `text` as a layout engine would, ligatures and kerning included.
pub fn run(fonts: &Fonts, font: FontId, size: f64, x: f64, y: f64, text: &str) -> GlyphRun {
    let data = &fonts.0[font.0 as usize];
    let face = rustybuzz::Face::from_slice(data, 0).expect("face");
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    let shaped = rustybuzz::shape(&face, &[], buffer);
    let unit = size / f64::from(face.units_per_em());
    let mut pen = 0.0;
    let glyphs = shaped
        .glyph_infos()
        .iter()
        .zip(shaped.glyph_positions())
        .map(|(info, place)| {
            let glyph = Glyph {
                id: info.glyph_id as u16,
                x: pt(pen + f64::from(place.x_offset) * unit),
                y: pt(-f64::from(place.y_offset) * unit),
                advance: pt(f64::from(place.x_advance) * unit),
                cluster: info.cluster,
            };
            pen += f64::from(place.x_advance) * unit;
            glyph
        })
        .collect();
    GlyphRun {
        font,
        size: pt(size),
        color: Color::BLACK,
        origin: at(x, y),
        scale: 1.0,
        fake_bold: false,
        fake_italic: false,
        variations: Vec::new(),
        glyphs,
        text: text.into(),
    }
}

pub fn width(run: &GlyphRun) -> f64 {
    run.glyphs.iter().map(|g| g.advance.to_pt()).sum()
}

pub type MediaMap = BTreeMap<MediaId, Arc<Media>>;

pub fn id(name: &str) -> MediaId {
    MediaId(name.to_owned())
}

pub fn media(map: &mut MediaMap, name: &str, mime: &str, bytes: Vec<u8>) {
    map.insert(id(name), Arc::new(Media { mime: mime.to_owned(), bytes }));
}

/// A gradient with a disc in a corner, so that cropping and flipping can be seen.
pub fn picture(format: ImageFormat) -> Vec<u8> {
    let image = image::RgbaImage::from_fn(120, 80, |x, y| {
        let disc = (x as i32 - 25).pow(2) + (y as i32 - 25).pow(2) < 300;
        if disc { image::Rgba([250, 220, 30, 255]) } else { image::Rgba([(x * 2) as u8, 60, (y * 3) as u8, 255]) }
    });
    let image = image::DynamicImage::ImageRgba8(image);
    let image = if format == ImageFormat::Jpeg { image::DynamicImage::ImageRgb8(image.to_rgb8()) } else { image };
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).expect("encode");
    out.into_inner()
}

pub const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80" viewBox="0 0 120 80">
<defs><linearGradient id="g"><stop offset="0" stop-color="#2a7"/><stop offset="1" stop-color="#27a"/></linearGradient></defs>
<rect width="120" height="80" rx="12" fill="url(#g)"/><circle cx="35" cy="40" r="22" fill="#fd3"/>
<path d="M60 65 L85 15 L110 65 Z" fill="none" stroke="#fff" stroke-width="5"/></svg>"##;

/// The test sheet: every kind of item, on one A4 page.
pub fn sheet() -> (Page, MediaMap, Fonts) {
    let fonts = fonts();
    let mut page = Page::new(Size::new(Length::mm(210.0), Length::mm(297.0)));
    let mut media_map = MediaMap::new();
    let items = &mut page.items;
    let text = |items: &mut Vec<Item>, run: GlyphRun| items.push(Item::Glyphs(run));

    let mut title = run(&fonts, CARLITO, 24.0, 40.0, 50.0, "Planche d’essai — office, affiche, fjord");
    title.color = Color::rgb(0x1f, 0x4e, 0x79);
    text(items, title);
    for (i, (font, line)) in [
        (SERIF, "Liberation Serif : Voix ambiguë d’un cœur qui, au zéphyr, préfère les jattes de kiwis."),
        (SANS, "Liberation Sans : AVATAR To Wa 0123456789 € « » … ½ ¾ © ® ™ ≠ ≤ ≥"),
        (CARLITO, "Carlito : the difficult office staff shuffled affluent files (ffi ffl fi fl)."),
        (MONO, "Liberation Mono : fn main() { println!(\"{}\", 42); }"),
        (DEJAVU, "DejaVu : Ελληνικά, Кириллица, → ∑ √ ∞ ☺"),
    ]
    .into_iter()
    .enumerate()
    {
        text(items, run(&fonts, font, 11.0, 40.0, 74.0 + 16.0 * i as f64, line));
    }
    for (i, size) in [6.0, 7.0, 8.0, 9.0, 10.0, 12.0, 14.0].into_iter().enumerate() {
        let x = 40.0 + [0.0, 40.0, 86.0, 138.0, 196.0, 262.0, 340.0][i];
        text(items, run(&fonts, SERIF, size, x, 162.0, &format!("Corps {size}")));
    }

    let mut bold = run(&fonts, SERIF, 14.0, 40.0, 184.0, "Faux gras");
    bold.fake_bold = true;
    text(items, bold);
    let mut italic = run(&fonts, SERIF, 14.0, 130.0, 184.0, "Faux italique");
    italic.fake_italic = true;
    text(items, italic);
    let mut wide = run(&fonts, SANS, 14.0, 240.0, 184.0, "Étiré 150 %");
    wide.scale = 1.5;
    Arc::make_mut(&mut wide.glyphs).iter_mut().for_each(|g| {
        g.x = g.x.scale(1.5);
        g.advance = g.advance.scale(1.5);
    });
    text(items, wide);
    let mut faded = run(&fonts, SANS, 14.0, 380.0, 184.0, "Demi-opaque");
    faded.color = Color { r: 200, g: 0, b: 0, a: 128 };
    text(items, faded);
    if fonts.0.len() > EMOJI.0 as usize {
        text(items, run(&fonts, EMOJI, 18.0, 470.0, 185.0, "😀🚀🌍"));
    }

    // Table, highlight and underline.
    items.push(Item::Rect { area: rect(40.0, 198.0, 250.0, 18.0), fill: Color::rgb(0xdd, 0xe8, 0xf5) });
    let line = |a: Point, b: Point, width: f64, dash: &[f64], color: Color| Item::Line {
        from: a,
        to: b,
        stroke: Stroke { color, width: pt(width), dash: dash.iter().map(|&d| pt(d)).collect() },
    };
    for row in 0..4 {
        let y = 198.0 + 18.0 * f64::from(row);
        items.push(line(at(40.0, y), at(290.0, y), 0.5, &[], Color::BLACK));
    }
    for x in [40.0, 140.0, 215.0, 290.0] {
        items.push(line(at(x, 198.0), at(x, 252.0), 0.5, &[], Color::BLACK));
    }
    for (row, cells) in [["Article", "Quantité", "Prix"], ["Crayon", "12", "3,40 €"], ["Cahier", "5", "11,00 €"]].iter().enumerate() {
        for (column, cell) in cells.iter().enumerate() {
            let x = [45.0, 145.0, 220.0][column];
            text(items, run(&fonts, CARLITO, 11.0, x, 211.0 + 18.0 * row as f64, cell));
        }
    }
    for (i, dash) in [&[][..], &[1.0, 2.0], &[6.0, 3.0], &[8.0, 3.0, 1.0, 3.0], &[4.0]].into_iter().enumerate() {
        let y = 202.0 + 11.0 * i as f64;
        items.push(line(at(310.0, y), at(450.0, y), 1.5, dash, Color::rgb(0x33, 0x33, 0x33)));
    }
    items.push(Item::Path {
        path: vec![
            PathStep::Move(at(470.0, 250.0)),
            PathStep::Curve(at(480.0, 180.0), at(510.0, 280.0), at(555.0, 205.0)),
            PathStep::Line(at(555.0, 250.0)),
            PathStep::Close,
        ],
        fill: Some(Color { r: 255, g: 170, b: 0, a: 160 }),
        stroke: Some(Stroke { color: Color::rgb(120, 60, 0), width: pt(2.0), dash: Vec::new() }),
    });

    // Every picture format, then cropping, opacity and a broken file.
    let formats = [
        ("png", ImageFormat::Png),
        ("jpeg", ImageFormat::Jpeg),
        ("gif", ImageFormat::Gif),
        ("webp", ImageFormat::WebP),
        ("bmp", ImageFormat::Bmp),
        ("tiff", ImageFormat::Tiff),
    ];
    for (i, (name, format)) in formats.into_iter().enumerate() {
        media(&mut media_map, name, "image/x-test", picture(format));
        let x = 40.0 + 87.0 * i as f64;
        items.push(Item::Image { area: rect(x, 270.0, 78.0, 52.0), media: id(name), source: Insets01::default(), opacity: 1.0 });
        text(items, run(&fonts, SANS, 8.0, x, 332.0, name));
    }
    media(&mut media_map, "svg", "image/svg+xml", SVG.as_bytes().to_vec());
    let mut broken = picture(ImageFormat::Png);
    broken.truncate(60);
    media(&mut media_map, "broken", "image/png", broken);
    let crop = Insets01 { top: 0.0, right: 0.5, bottom: 0.4, left: 0.0 };
    for (i, (name, label, source, opacity)) in [
        ("svg", "SVG", Insets01::default(), 1.0),
        ("png", "recadré", crop, 1.0),
        ("png", "opacité 40 %", Insets01::default(), 0.4),
        ("svg", "SVG recadré", crop, 1.0),
        ("broken", "abîmée", Insets01::default(), 1.0),
        ("absent", "absente", Insets01::default(), 1.0),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 40.0 + 87.0 * i as f64;
        items.push(Item::Image { area: rect(x, 342.0, 78.0, 52.0), media: id(name), source, opacity });
        text(items, run(&fonts, SANS, 8.0, x, 404.0, label));
    }

    // Turned, flipped and clipped groups.
    let boxed = |x: f64, label: &str| -> Vec<Item> {
        vec![
            Item::Rect { area: rect(x, 440.0, 110.0, 50.0), fill: Color::rgb(0xee, 0xee, 0xcc) },
            Item::Glyphs(run(&fonts, SANS, 13.0, x + 8.0, 462.0, label)),
            Item::Image { area: rect(x + 60.0, 466.0, 33.0, 22.0), media: id("png"), source: Insets01::default(), opacity: 1.0 },
        ]
    };
    for (i, (rotation, flip_horizontal, flip_vertical, clip, label)) in [
        (15.0, false, false, false, "Tourné de 15°"),
        (-90.0, false, false, false, "Quart de tour"),
        (0.0, true, false, false, "Miroir"),
        (0.0, false, false, true, "Texte coupé au bord du cadre"),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 45.0 + 135.0 * i as f64;
        items.push(Item::Group {
            area: rect(x, 440.0, 110.0, 50.0),
            rotation,
            flip_horizontal,
            flip_vertical,
            clip,
            items: boxed(x, label),
        });
    }

    let mut link = run(&fonts, CARLITO, 12.0, 40.0, 540.0, "Un lien vers le site du projet");
    link.color = Color::rgb(0x05, 0x63, 0xc1);
    let w = width(&link);
    page.links.push(Link { area: rect(40.0, 529.0, w, 15.0), target: LinkTarget::Url("https://example.org/rustytext".into()) });
    items.push(line(at(40.0, 542.0), at(40.0 + w, 542.0), 0.6, &[], link.color));
    text(items, link);
    page.links.push(Link { area: rect(40.0, 548.0, 100.0, 15.0), target: LinkTarget::Page { index: 1, at: at(0.0, 0.0) } });
    text(items, run(&fonts, CARLITO, 12.0, 40.0, 560.0, "Aller à la page 2"));
    for i in 0..16 {
        let line = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore.";
        text(items, run(&fonts, SERIF, 10.5, 40.0, 590.0 + 14.0 * f64::from(i), line));
    }
    (page, media_map, fonts)
}

/// A page full of text: 62 lines, about 6 000 glyphs.
pub fn dense() -> (Page, Fonts) {
    let fonts = fonts();
    let mut page = Page::new(Size::new(Length::mm(210.0), Length::mm(297.0)));
    let line = "Portez ce vieux whisky au juge blond qui fume, près de la fenêtre où il a fini d’écrire son long rapport.";
    for i in 0..62 {
        let font = [SERIF, SANS, CARLITO][i % 3];
        page.items.push(Item::Glyphs(run(&fonts, font, 10.0, 40.0, 40.0 + 12.4 * i as f64, line)));
    }
    (page, fonts)
}
