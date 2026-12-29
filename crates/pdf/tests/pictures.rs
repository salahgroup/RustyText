//! Pictures and drawings, checked on the pixels poppler renders.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use rt_core::{Color, Length};
use rt_scene::{Insets01, Item, PathStep, Stroke};
use std::io::Cursor;

/// Left half red, right half blue.
fn flag(format: ImageFormat) -> Vec<u8> {
    let image = RgbImage::from_fn(40, 20, |x, _| if x < 20 { Rgb([230, 0, 0]) } else { Rgb([0, 0, 230]) });
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(image).write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn is(picture: &RgbImage, x: u32, y: u32, color: [u8; 3]) -> bool {
    picture.get_pixel(x, y).0.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 30)
}

const RED: [u8; 3] = [230, 0, 0];
const BLUE: [u8; 3] = [0, 0, 230];
const WHITE: [u8; 3] = [255, 255, 255];
const GRAY: [u8; 3] = [230, 230, 230];

fn shown(area: rt_core::Rect, name: &str, source: Insets01, opacity: f64) -> Item {
    Item::Image { area, media: rt_document::MediaId(name.into()), source, opacity }
}

#[test]
fn every_format_is_drawn() {
    use ImageFormat::{Bmp, Gif, Jpeg, Png, Tiff, WebP};
    let formats = [("png", Png), ("jpg", Jpeg), ("gif", Gif), ("webp", WebP), ("bmp", Bmp), ("tif", Tiff)];
    let files: Vec<_> = formats.iter().map(|(name, f)| (*name, flag(*f))).collect();
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="20" height="20" fill="#e60000"/><rect x="20" width="20" height="20" fill="#0000e6"/></svg>"##;
    let mut entries: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (*n, b.as_slice())).collect();
    entries.push(("svg", svg));
    let media = media(&entries);
    let items: Vec<Item> = entries.iter().enumerate().map(|(i, (n, _))| image(n, area(20.0, 10.0 + 35.0 * i as f64, 60.0, 30.0))).collect();
    for archive in [false, true] {
        let pdf = save("formats", &export(&[page(items.clone())], &media, archive));
        let picture = render("formats", &pdf);
        for (i, (name, _)) in entries.iter().enumerate() {
            let y = 25 + 35 * i as u32;
            assert!(is(&picture, 30, y, RED) && is(&picture, 70, y, BLUE), "{name}: {:?}", picture.get_pixel(30, y));
        }
    }
}

#[test]
fn pictures_are_cropped_faded_and_framed_when_damaged() {
    let png = flag(ImageFormat::Png);
    let jpg = flag(ImageFormat::Jpeg);
    let media = media(&[
        ("a", &png),
        ("cut-png", &png[..png.len() / 2]),
        ("cut-jpg", &jpg[..jpg.len() - 40]),
        ("junk", b"not a picture"),
        ("bad-svg", b"<svg><g></svg>"),
    ]);
    let cut_left = Insets01 { left: 0.5, ..Default::default() };
    let items = vec![
        shown(area(10.0, 10.0, 80.0, 40.0), "a", cut_left, 1.0),
        shown(area(110.0, 10.0, 80.0, 40.0), "a", Default::default(), 0.5),
        image("cut-png", area(10.0, 60.0, 40.0, 40.0)),
        image("cut-jpg", area(60.0, 60.0, 40.0, 40.0)),
        image("junk", area(110.0, 60.0, 40.0, 40.0)),
        image("bad-svg", area(160.0, 60.0, 40.0, 40.0)),
        image("absent", area(210.0, 60.0, 40.0, 40.0)),
    ];
    let pdf = save("crop", &export(&[page(items)], &media, false));
    let picture = render("crop", &pdf);
    // Only the blue half remains, and nothing spills out of the area.
    assert!(is(&picture, 20, 30, BLUE) && is(&picture, 80, 30, BLUE));
    assert!(is(&picture, 5, 30, WHITE) && is(&picture, 95, 30, WHITE));
    assert!(is(&picture, 120, 30, [242, 127, 127]), "{:?}", picture.get_pixel(120, 30));
    for x in [30, 80, 130, 180, 230] {
        assert!(is(&picture, x, 80, GRAY), "{x}: {:?}", picture.get_pixel(x, 80));
    }
}

#[test]
fn equal_pictures_are_written_once_and_jpeg_is_copied() {
    let noisy = DynamicImage::ImageRgb8(RgbImage::from_fn(200, 200, |x, y| {
        let v = x.wrapping_mul(7919) ^ y.wrapping_mul(104_729);
        Rgb([v as u8, (v >> 3) as u8, (v >> 6) as u8])
    }));
    let mut jpg = Cursor::new(Vec::new());
    noisy.write_to(&mut jpg, ImageFormat::Jpeg).unwrap();
    let jpg = jpg.into_inner();
    let media = media(&[("one", &jpg), ("two", &jpg)]);
    let pages: Vec<_> =
        (0..5).map(|_| page(vec![image("one", area(10.0, 10.0, 100.0, 100.0)), image("two", area(120.0, 10.0, 50.0, 50.0))])).collect();
    let bytes = export(&pages, &media, false);
    assert!(bytes.len() < jpg.len() + 6000, "{} for {}", bytes.len(), jpg.len());
    assert!(bytes.windows(jpg.len()).any(|w| w == jpg), "the JPEG data is not the original");
    let list = poppler("pdfimages", &["-list"], &save("shared", &bytes));
    let objects: std::collections::BTreeSet<&str> = list.lines().skip(2).filter_map(|l| l.split_whitespace().nth(10)).collect();
    assert_eq!(objects.len(), 1, "{list}");
}

#[test]
fn shapes_dashes_rotations_and_clips_are_drawn() {
    let black = |width, dash: &[f64]| Stroke { color: Color::BLACK, width: Length::pt(width), dash: dash.iter().map(|d| pt(*d)).collect() };
    let red = Color::rgb(230, 0, 0);
    let blue = Color::rgb(0, 0, 230);
    let group =
        |area, rotation, flip_horizontal, clip, items| Item::Group { area, rotation, flip_horizontal, flip_vertical: false, clip, items };
    let items = vec![
        Item::Line { from: at(10.0, 20.0), to: at(210.0, 20.0), stroke: black(4.0, &[20.0, 20.0]) },
        Item::Path {
            path: vec![
                PathStep::Move(at(10.0, 40.0)),
                PathStep::Line(at(60.0, 40.0)),
                PathStep::Curve(at(60.0, 70.0), at(40.0, 90.0), at(10.0, 90.0)),
                PathStep::Close,
            ],
            fill: Some(red),
            stroke: Some(black(2.0, &[])),
        },
        // A wide bar turned a quarter becomes a tall one about the same centre.
        group(area(100.0, 100.0, 80.0, 20.0), 90.0, false, false, vec![Item::Rect { area: area(100.0, 100.0, 80.0, 20.0), fill: red }]),
        // Flipped: what is on the left shows on the right.
        group(area(10.0, 150.0, 80.0, 20.0), 0.0, true, false, vec![Item::Rect { area: area(10.0, 150.0, 20.0, 20.0), fill: blue }]),
        group(area(100.0, 150.0, 40.0, 40.0), 0.0, false, true, vec![Item::Rect { area: area(60.0, 130.0, 200.0, 100.0), fill: blue }]),
        Item::Rect { area: area(200.0, 200.0, 50.0, 50.0), fill: Color { a: 128, ..Color::BLACK } },
    ];
    let pdf = save("shapes", &export(&[page(items)], &Default::default(), false));
    let p = render("shapes", &pdf);
    assert!(is(&p, 20, 20, [0, 0, 0]) && is(&p, 40, 20, WHITE) && is(&p, 60, 20, [0, 0, 0]));
    assert!(is(&p, 30, 55, RED) && is(&p, 55, 85, WHITE));
    assert!(is(&p, 140, 75, RED) && is(&p, 140, 145, RED) && is(&p, 110, 110, WHITE));
    assert!(is(&p, 80, 160, BLUE) && is(&p, 20, 160, WHITE));
    assert!(is(&p, 120, 170, BLUE) && is(&p, 90, 170, WHITE) && is(&p, 150, 170, WHITE) && is(&p, 120, 195, WHITE));
    assert!(is(&p, 225, 225, [127, 127, 127]));
}

#[test]
fn hostile_drawings_do_not_crash() {
    let far = rt_core::Point::new(Length(i64::MAX), Length(i64::MIN));
    let mut items = vec![
        Item::Path { path: vec![PathStep::Curve(far, far, far), PathStep::Close], fill: Some(Color::BLACK), stroke: None },
        Item::Path { path: Vec::new(), fill: Some(Color::BLACK), stroke: None },
        Item::Line { from: far, to: far, stroke: Stroke { color: Color::BLACK, width: Length(i64::MAX), dash: vec![Length(-1)] } },
        shown(area(0.0, 0.0, 10.0, 10.0), "junk", Insets01 { left: f64::NAN, right: 2.0, ..Default::default() }, f64::NAN),
    ];
    let wrap = |items| Item::Group {
        area: Default::default(),
        rotation: f64::INFINITY,
        flip_horizontal: true,
        flip_vertical: true,
        clip: false,
        items,
    };
    items.push(wrap(items.clone()));
    assert!(export(&[page(items.clone())], &Default::default(), true).starts_with(b"%PDF"));
    for _ in 0..100 {
        items = vec![wrap(items)];
    }
    let result = rt_pdf::write(&[page(items)], &Default::default(), &fonts(), &Default::default(), &Default::default());
    assert!(matches!(result, Err(rt_core::Error::TooLarge(_))));
}

#[test]
fn svg_pictures_cannot_read_files_and_their_text_is_searchable() {
    let secret = folder().join("secret.png");
    std::fs::write(&secret, flag(ImageFormat::Png)).unwrap();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200" height="100">
<image xlink:href="{}" width="100" height="50"/><text x="10" y="80" font-family="Carlito" font-size="20">Mot dans le dessin</text></svg>"#,
        secret.display()
    );
    let media = media(&[("s", svg.as_bytes())]);
    let pdf = save("svgtext", &export(&[page(vec![image("s", area(0.0, 0.0, 200.0, 100.0))])], &media, true));
    assert!(poppler("pdftotext", &[], &pdf).contains("Mot dans le dessin"));
    assert!(is(&render("svgtext", &pdf), 20, 10, WHITE));
}

#[test]
fn a_drawing_repeated_on_every_page_is_written_once() {
    let paths: String =
        (0..300).map(|i| format!(r##"<path d="M{i} 0L{} 90C{i} 50 {i} 20 0 {i}Z" fill="#336699"/>"##, i * 7 % 100)).collect();
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">{paths}</svg>"#);
    let media = media(&[("s", svg.as_bytes())]);
    let size = |pages: usize| {
        let page = || page(vec![image("s", area(10.0, 10.0, 50.0, 50.0)), image("s", area(80.0, 10.0, 200.0, 200.0))]);
        export(&(0..pages).map(|_| page()).collect::<Vec<_>>(), &media, false).len()
    };
    let (one, ten) = (size(1), size(10));
    assert!(ten < one + 9 * 600, "{one} then {ten}");
}
