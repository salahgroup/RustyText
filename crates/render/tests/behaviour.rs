mod common;

use common::*;
use image::ImageFormat;
use rt_core::{Color, Length, Size};
use rt_render::{Image, Renderer};
use rt_scene::{Insets01, Item, Page, PathStep, Stroke};

const RED: Color = Color::rgb(255, 0, 0);
const WHITE: [u8; 4] = [255; 4];

fn page(items: Vec<Item>) -> Page {
    Page { items, ..Page::new(Size::new(Length::pt(100.0), Length::pt(100.0))) }
}

fn paint(items: Vec<Item>, media: &MediaMap) -> Image {
    Renderer::default().page(&page(items), media, &fonts(), 1.0)
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * image.width + x) * 4) as usize;
    [image.pixels[at], image.pixels[at + 1], image.pixels[at + 2], image.pixels[at + 3]]
}

/// Total darkness, a measure of how much ink there is.
fn ink(image: &Image) -> u64 {
    image.pixels.as_chunks::<4>().0.iter().map(|p| 255 - u64::from(p[0])).sum()
}

fn text(change: impl FnOnce(&mut rt_scene::GlyphRun)) -> Image {
    let mut run = run(&fonts(), SERIF, 40.0, 10.0, 60.0, "lll");
    change(&mut run);
    paint(vec![Item::Glyphs(run)], &MediaMap::new())
}

#[test]
fn background_and_rectangle_are_exact() {
    let fill = Item::Rect { area: rect(10.0, 20.0, 30.0, 10.0), fill: RED };
    let image = paint(vec![fill.clone()], &MediaMap::new());
    assert_eq!((pixel(&image, 10, 20), pixel(&image, 39, 29)), ([255, 0, 0, 255], [255, 0, 0, 255]));
    assert_eq!((pixel(&image, 9, 20), pixel(&image, 40, 29), pixel(&image, 10, 30)), (WHITE, WHITE, WHITE));
    let blue = Page { background: Some(Color { r: 0, g: 0, b: 255, a: 128 }), ..page(Vec::new()) };
    let image = Renderer::default().page(&blue, &MediaMap::new(), &fonts(), 1.0);
    assert_eq!(pixel(&image, 0, 0), [0, 0, 255, 128], "alpha stays straight");
}

#[test]
fn dashes_leave_gaps_and_full_lines_do_not() {
    let line = |dash: &[f64]| Item::Line {
        from: at(0.0, 50.0),
        to: at(100.0, 50.0),
        stroke: Stroke { color: Color::BLACK, width: pt(4.0), dash: dash.iter().map(|&d| pt(d)).collect() },
    };
    let dashed = paint(vec![line(&[10.0, 10.0])], &MediaMap::new());
    assert_eq!((pixel(&dashed, 5, 50), pixel(&dashed, 15, 50)), ([0, 0, 0, 255], WHITE));
    // An odd list repeats itself, as in OpenDocument and SVG.
    assert_eq!(pixel(&paint(vec![line(&[10.0])], &MediaMap::new()), 15, 50), WHITE);
    assert_eq!(pixel(&paint(vec![line(&[])], &MediaMap::new()), 15, 50), [0, 0, 0, 255]);
}

#[test]
fn curves_are_filled() {
    let path = vec![PathStep::Move(at(10.0, 90.0)), PathStep::Curve(at(10.0, 10.0), at(90.0, 10.0), at(90.0, 90.0)), PathStep::Close];
    let image = paint(vec![Item::Path { path, fill: Some(RED), stroke: None }], &MediaMap::new());
    assert_eq!((pixel(&image, 50, 50), pixel(&image, 15, 20)), ([255, 0, 0, 255], WHITE));
}

#[test]
fn groups_clip_turn_and_flip() {
    let group = |rotation, flip_horizontal, clip| Item::Group {
        area: rect(20.0, 20.0, 60.0, 60.0),
        rotation,
        flip_horizontal,
        flip_vertical: false,
        clip,
        items: vec![Item::Rect { area: rect(0.0, 20.0, 40.0, 10.0), fill: RED }],
    };
    let red = [255, 0, 0, 255];
    let none = MediaMap::new();
    let plain = paint(vec![group(0.0, false, false)], &none);
    assert_eq!(pixel(&plain, 5, 25), red);
    let cut = paint(vec![group(0.0, false, true)], &none);
    assert_eq!((pixel(&cut, 5, 25), pixel(&cut, 30, 25)), (WHITE, red));
    // A quarter turn clockwise takes the bar at the top left to the top right.
    let turned = paint(vec![group(90.0, false, false)], &none);
    assert_eq!((pixel(&turned, 75, 5), pixel(&turned, 25, 25)), (red, WHITE));
    let flipped = paint(vec![group(0.0, true, false)], &none);
    assert_eq!((pixel(&flipped, 80, 25), pixel(&flipped, 30, 25)), (red, WHITE));
}

#[test]
fn pictures_are_cropped_and_faded() {
    let mut media = MediaMap::new();
    let halves = image::RgbImage::from_fn(10, 10, |x, _| if x < 5 { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) });
    let mut bytes = std::io::Cursor::new(Vec::new());
    halves.write_to(&mut bytes, ImageFormat::Png).expect("test data");
    // The declared type is wrong on purpose.
    common::media(&mut media, "p", "image/jpeg", bytes.into_inner());
    let show = |source, opacity| paint(vec![Item::Image { area: rect(0.0, 0.0, 100.0, 100.0), media: id("p"), source, opacity }], &media);
    let whole = show(Insets01::default(), 1.0);
    assert_eq!((pixel(&whole, 10, 50), pixel(&whole, 90, 50)), ([255, 0, 0, 255], [0, 0, 255, 255]));
    let right = show(Insets01 { left: 0.6, ..Insets01::default() }, 1.0);
    assert_eq!(pixel(&right, 10, 50), [0, 0, 255, 255]);
    let outward = show(Insets01 { left: -1.0, ..Insets01::default() }, 1.0);
    assert_eq!(pixel(&outward, 25, 50), WHITE, "a negative crop leaves a margin");
    assert!(pixel(&show(Insets01::default(), 0.5), 10, 50)[1].abs_diff(127) <= 1);
}

#[test]
fn every_format_is_shown_and_a_large_reduction_is_smooth() {
    let formats = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP, ImageFormat::Bmp, ImageFormat::Tiff];
    let mut media = MediaMap::new();
    let area = rect(0.0, 0.0, 90.0, 60.0);
    for format in formats {
        common::media(&mut media, "p", "", picture(format));
        let image = paint(vec![Item::Image { area, media: id("p"), source: Insets01::default(), opacity: 1.0 }], &media);
        let disc = pixel(&image, 19, 19);
        assert!(disc[0] > 200 && disc[1] > 180 && disc[2] < 90, "{format:?}: {disc:?}");
    }
    common::media(&mut media, "svg", "image/svg+xml", SVG.into());
    let image = paint(vec![Item::Image { area, media: id("svg"), source: Insets01::default(), opacity: 1.0 }], &media);
    assert_eq!(pixel(&image, 26, 30), [0xff, 0xdd, 0x33, 255]);
    // One black column in two, reduced eight times, must give grey and not stripes.
    let stripes = image::GrayImage::from_fn(800, 800, |x, _| image::Luma([if x % 2 == 0 { 0 } else { 255 }]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    stripes.write_to(&mut bytes, ImageFormat::Png).expect("test data");
    common::media(&mut media, "s", "", bytes.into_inner());
    let image =
        paint(vec![Item::Image { area: rect(0.0, 0.0, 100.0, 100.0), media: id("s"), source: Insets01::default(), opacity: 1.0 }], &media);
    assert!((120..136).contains(&pixel(&image, 50, 50)[0]), "{:?}", pixel(&image, 50, 50));
}

#[test]
fn fake_styles_stretch_and_subpixel_positions_change_the_glyphs() {
    let plain = text(|_| {});
    assert!(ink(&text(|r| r.fake_bold = true)) > ink(&plain) * 11 / 10);
    assert_ne!(text(|r| r.fake_italic = true).pixels, plain.pixels);
    assert!(ink(&text(|r| r.scale = 2.0)) > ink(&plain) * 3 / 2);
    assert_ne!(text(|r| r.origin.x += pt(0.25)).pixels, plain.pixels);
    assert_eq!(ink(&text(|r| r.color.a = 0)), 0);
    // Edges are smoothed.
    assert!(plain.pixels.as_chunks::<4>().0.iter().any(|p| (40..215).contains(&p[0])));
}

#[test]
fn cached_and_turned_glyphs_agree() {
    let glyphs = Item::Glyphs(run(&fonts(), SERIF, 40.0, 20.0, 60.0, "Ag"));
    let upright = paint(vec![glyphs.clone()], &MediaMap::new());
    // A full turn goes through the uncached path without moving anything.
    let area = rect(0.0, 0.0, 100.0, 100.0);
    let half = |items| Item::Group { area, rotation: 180.0, flip_horizontal: false, flip_vertical: false, clip: false, items };
    let turned = paint(vec![half(vec![half(vec![glyphs])])], &MediaMap::new());
    let difference: u64 = upright.pixels.iter().zip(&turned.pixels).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    assert!(difference / 3 < ink(&upright) / 8, "{difference} for {}", ink(&upright));
}

#[test]
fn a_region_is_a_crop_of_the_page() {
    let (page, media, fonts) = sheet();
    let mut renderer = Renderer::default();
    let scale = 2.0;
    let full = renderer.page(&page, &media, &fonts, scale);
    for area in [rect(37.0, 20.0, 200.0, 90.0), rect(30.5, 330.25, 300.0, 180.0), rect(400.0, 700.0, 500.0, 500.0)] {
        let part = renderer.region(&page, &media, &fonts, scale, area);
        let (x0, y0) = ((area.origin.x.to_pt() * scale).floor() as u32, (area.origin.y.to_pt() * scale).floor() as u32);
        assert!(part.width >= (area.size.width.to_pt() * scale) as u32);
        let mut differing = 0;
        for y in 0..part.height.min(full.height.saturating_sub(y0)) {
            for x in 0..part.width.min(full.width.saturating_sub(x0)) {
                let (a, b) = (pixel(&part, x, y), pixel(&full, x0 + x, y0 + y));
                differing += usize::from((0..4).any(|c| a[c].abs_diff(b[c]) > 8));
            }
        }
        assert!(differing * 2000 < (part.width * part.height) as usize, "{differing} pixels differ in {area:?}");
    }
}

#[test]
fn a_strong_zoom_stays_sharp_and_bounded() {
    let mut media = MediaMap::new();
    common::media(&mut media, "svg", "", SVG.into());
    let items = vec![
        Item::Image { area: rect(0.0, 0.0, 90.0, 60.0), media: id("svg"), source: Insets01::default(), opacity: 1.0 },
        Item::Glyphs(run(&fonts(), SERIF, 40.0, 10.0, 90.0, "Zoom")),
    ];
    let mut renderer = Renderer::default();
    let part = renderer.region(&page(items.clone()), &media, &fonts(), 100.0, rect(20.0, 25.0, 8.0, 6.0));
    assert_eq!((part.width, part.height), (800, 600));
    assert_eq!(pixel(&part, 400, 300), [0xff, 0xdd, 0x33, 255], "inside the disc of the SVG");
    let huge = renderer.page(&page(items), &media, &fonts(), 1e6);
    assert!(f64::from(huge.width) * f64::from(huge.height) <= rt_render::MAX_PIXELS * 1.01 && huge.width > 1000);
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(renderer.page(&page(Vec::new()), &media, &fonts(), scale).width, 0);
    }
}

/// Uses a variable font of the LibreOffice reference install; the bundled fonts have no axis.
#[test]
fn the_weight_axis_of_a_variable_font_is_applied() {
    // `$SOFFICE` is the `program/soffice` of an installation.
    let soffice = std::env::var_os("SOFFICE").map(std::path::PathBuf::from).unwrap_or_default();
    let path = soffice.ancestors().nth(2).map(|root| root.join("share/fonts/truetype/ReemKufi.ttf")).unwrap_or_default();
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!("skipped: no {} (set SOFFICE)", path.display());
        return;
    };
    let fonts = Fonts(vec![std::sync::Arc::new(bytes)]);
    let weighted = |weight: f32| {
        let mut run = run(&fonts, SERIF, 60.0, 5.0, 70.0, "Hn");
        run.variations = vec![(*b"wght", weight)];
        Renderer::default().page(&page(vec![Item::Glyphs(run)]), &MediaMap::new(), &fonts, 1.0)
    };
    assert!(ink(&weighted(700.0)) > ink(&weighted(400.0)) * 11 / 10);
}

/// Fonts that answer to no number at all: only the list can give them to the text of a picture.
struct ListOnly(Fonts);

impl rt_scene::FontSource for ListOnly {
    fn font(&self, _: rt_scene::FontId) -> Option<(std::sync::Arc<Vec<u8>>, u32)> {
        None
    }
    fn files(&self) -> Vec<(std::sync::Arc<Vec<u8>>, u32)> {
        rt_scene::FontSource::files(&self.0)
    }
}

#[test]
fn text_in_an_svg_picture_uses_the_listed_fonts() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><text x="5" y="70" font-size="50" font-family="Carlito">lll</text></svg>"#;
    let mut map = MediaMap::new();
    media(&mut map, "t", "image/svg+xml", svg.as_bytes().to_vec());
    let item = Item::Image { area: rect(0.0, 0.0, 100.0, 100.0), media: id("t"), source: Insets01::default(), opacity: 1.0 };
    let drawn = Renderer::default().page(&page(vec![item]), &map, &ListOnly(fonts()), 1.0);
    assert!(ink(&drawn) > 10_000, "{}", ink(&drawn));
}
