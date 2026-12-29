//! Damaged and hostile input: a grey frame or nothing, never a crash, a hang or unbounded memory.

mod common;

use common::*;
use image::ImageFormat;
use rt_core::{Length, Point, Size};
use rt_document::Media;
use rt_render::picture::{Picture, decode};
use rt_render::{MAX_GROUP_DEPTH, Renderer};
use rt_scene::{Insets01, Item, Page, PathStep, Stroke};
use std::io::Write;

fn decodes(bytes: Vec<u8>) -> bool {
    decode(&Media { mime: String::new(), bytes }, &fonts()).is_some()
}

fn svg(body: &str) -> Vec<u8> {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10">{body}</svg>"#)
        .into_bytes()
}

#[test]
fn truncated_and_scrambled_pictures_never_panic() {
    let formats = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP, ImageFormat::Bmp, ImageFormat::Tiff];
    let mut files: Vec<_> = formats.map(picture).into();
    files.push(SVG.into());
    for file in files {
        for length in (0..file.len()).step_by(file.len() / 40 + 1) {
            decodes(file[..length].to_vec());
        }
        // A simple generator: the same damage on every run.
        let mut seed = 12345u64;
        for _ in 0..150 {
            let mut damaged = file.clone();
            for _ in 0..6 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let at = (seed >> 33) as usize % damaged.len().min(600);
                damaged[at] = (seed >> 7) as u8;
            }
            decodes(damaged);
        }
    }
}

#[test]
fn a_picture_announcing_a_huge_size_is_refused() {
    let mut bytes = picture(ImageFormat::Bmp);
    bytes[18..22].copy_from_slice(&100_000i32.to_le_bytes());
    bytes[22..26].copy_from_slice(&100_000i32.to_le_bytes());
    assert!(!decodes(bytes));
    assert!(!decodes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1e9"/>"#.to_vec()));
}

#[test]
fn hostile_svg_is_refused_and_reads_no_file() {
    let nested = format!("{}{}", "<g>".repeat(100_000), "</g>".repeat(100_000));
    assert!(!decodes(svg(&nested)));
    let mut laughs = String::from(r#"<g id="a0"><rect width="1" height="1"/></g>"#);
    for i in 1..20 {
        laughs += &format!(r##"<g id="a{i}">{}</g>"##, format!(r##"<use href="#a{}"/>"##, i - 1).repeat(10));
    }
    assert!(!decodes(svg(&laughs)));
    let chain: String =
        (0..5000).map(|i| format!(r##"<mask id="m{i}"><rect mask="url(#m{})" width="1" height="1"/></mask>"##, i + 1)).collect();
    assert!(!decodes(svg(&chain)));
    assert!(!decodes(
        br#"<!DOCTYPE svg [<!ENTITY a "aaaa">]><svg xmlns="http://www.w3.org/2000/svg" width="1" height="1">&a;</svg>"#.to_vec()
    ));
    let mut bomb = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    bomb.write_all(&svg(&" ".repeat(64 << 20))).expect("test data");
    assert!(!decodes(bomb.finish().expect("test data")));
    // An ordinary compressed file is read.
    let mut small = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    small.write_all(SVG.as_bytes()).expect("test data");
    assert!(decodes(small.finish().expect("test data")));

    let path = format!("{}/secret.png", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&path, picture(ImageFormat::Png)).expect("test data");
    let body = svg(&format!(r#"<image xlink:href="{path}" width="10" height="10"/>"#));
    let Some(Picture::Svg(tree)) = decode(&Media { mime: String::new(), bytes: body }, &fonts()) else { unreachable!("valid SVG") };
    assert!(!tree.root().has_children(), "the file named by the SVG was read");
}

#[test]
fn absurd_geometry_ends_quickly() {
    let far = Point::new(Length(i64::MAX / 4), Length(i64::MIN / 4));
    let stroke = Stroke { color: rt_core::Color::BLACK, width: pt(1.0), dash: vec![Length(1), Length(1)] };
    let mut items = vec![
        Item::Line { from: at(0.0, 0.0), to: far, stroke: stroke.clone() },
        Item::Line { from: at(0.0, 0.0), to: at(1e7, 0.0), stroke: stroke.clone() },
        Item::Path {
            path: vec![PathStep::Line(far), PathStep::Curve(far, far, far), PathStep::Close],
            fill: Some(rt_core::Color::BLACK),
            stroke: Some(stroke),
        },
        Item::Rect { area: rect(0.0, 0.0, -5.0, 1e9), fill: rt_core::Color::BLACK },
        Item::Image {
            area: rect(0.0, 0.0, 1e8, 1e8),
            media: id("p"),
            source: Insets01 { left: f64::NAN, ..Insets01::default() },
            opacity: f64::NAN,
        },
    ];
    let mut huge = run(&fonts(), SERIF, 1e6, 0.0, 0.0, "W");
    huge.scale = 50.0;
    items.push(Item::Glyphs(huge.clone()));
    huge.size = pt(f64::MAX);
    huge.scale = f64::NAN;
    items.push(Item::Glyphs(huge));
    let mut group = Item::Group {
        area: rect(0.0, 0.0, 0.0, 0.0),
        rotation: f64::INFINITY,
        flip_horizontal: true,
        flip_vertical: true,
        clip: true,
        items: items.clone(),
    };
    for _ in 0..MAX_GROUP_DEPTH * 3 {
        group = Item::Group {
            area: rect(0.0, 0.0, 50.0, 50.0),
            rotation: 7.0,
            flip_horizontal: false,
            flip_vertical: false,
            clip: true,
            items: vec![group],
        };
    }
    items.push(group);
    let mut media = MediaMap::new();
    common::media(&mut media, "p", "", picture(ImageFormat::Png));
    let page = Page { items, ..Page::new(Size::new(pt(100.0), pt(100.0))) };
    let start = std::time::Instant::now();
    Renderer::default().page(&page, &media, &fonts(), 2.0);
    assert!(start.elapsed().as_secs() < 30);
}
