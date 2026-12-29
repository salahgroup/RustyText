//! Everything a page can hold, at once. Set `VERAPDF` to the veraPDF program to check the archive too.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use rt_core::{Color, Length};
use rt_pdf::{PdfOptions, write};
use rt_scene::{Item, Link, LinkTarget, Page, PathStep, Stroke};
use std::process::Command;
use std::sync::Arc;

const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="80">
<defs><linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue" stop-opacity="0.3"/></linearGradient>
<pattern id="p" width="8" height="8" patternUnits="userSpaceOnUse"><circle cx="4" cy="4" r="3" fill="green"/></pattern>
<filter id="f"><feGaussianBlur stdDeviation="2"/></filter>
<mask id="m"><rect x="150" width="50" height="40" fill="white"/></mask></defs>
<rect width="70" height="40" fill="url(#g)"/><rect x="75" width="40" height="40" fill="url(#p)"/>
<circle cx="135" cy="20" r="14" fill="orange" filter="url(#f)"/><rect x="150" width="50" height="80" fill="purple" mask="url(#m)"/>
<text x="4" y="66" font-family="Carlito" font-size="18">Texte du SVG</text></svg>"##;

fn translucent_png() -> Vec<u8> {
    let image = RgbaImage::from_fn(64, 64, |x, y| Rgba([(x * 4) as u8, (y * 4) as u8, 120, (x * 4) as u8]));
    let mut out = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image).write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

fn text_page() -> Arc<Page> {
    let fonts = fonts();
    let styled = |y, text, change: &dyn Fn(&mut rt_scene::GlyphRun)| {
        let mut run = run(&fonts, CARLITO, 16.0, at(20.0, y), text);
        change(&mut run);
        Item::Glyphs(run)
    };
    let mut items = vec![
        line(&fonts, CARLITO, 24.0, "Carlito : efficacité, «été» officiel"),
        line(&fonts, SERIF, 46.0, "Liberation Serif : affluent"),
        styled(70.0, "Faux gras", &|r| r.fake_bold = true),
        styled(92.0, "Faux italique", &|r| r.fake_italic = true),
        styled(114.0, "Rouge translucide, gras", &|r| {
            r.color = Color { r: 200, g: 0, b: 0, a: 110 };
            r.fake_bold = true;
        }),
        // One run per script, as a layout engine does.
        Item::Glyphs(run(&fonts, DEJAVU, 14.0, at(40.0, 140.0), "العربية لا إله")),
        Item::Glyphs(run(&fonts, DEJAVU, 14.0, at(180.0, 140.0), "שלום עולם")),
        line(&fonts, CARLITO, 164.0, "Manquant : \u{4e00}."),
    ];
    if rt_scene::FontSource::font(&fonts, CFF).is_some() {
        items.push(line(&fonts, CFF, 188.0, "Police CFF : Voilà, fi fl."));
    }
    let mut page = Page { background: Some(Color::rgb(0xff, 0xfd, 0xf0)), ..(*page(items)).clone() };
    page.links = vec![Link { area: area(20.0, 12.0, 200.0, 16.0), target: LinkTarget::Url("https://example.org".into()) }];
    Arc::new(page)
}

fn drawing_page() -> Arc<Page> {
    let stroke =
        |width, dash: &[f64]| Stroke { color: Color::BLACK, width: Length::pt(width), dash: dash.iter().map(|d| pt(*d)).collect() };
    let fonts = fonts();
    page(vec![
        image("svg", area(10.0, 10.0, 200.0, 80.0)),
        image("png", area(220.0, 10.0, 64.0, 64.0)),
        Item::Line { from: at(10.0, 100.0), to: at(290.0, 100.0), stroke: stroke(1.0, &[1.0, 2.0]) },
        Item::Line { from: at(10.0, 108.0), to: at(290.0, 108.0), stroke: stroke(2.0, &[8.0, 3.0, 2.0, 3.0]) },
        Item::Path {
            path: vec![PathStep::Move(at(20.0, 200.0)), PathStep::Curve(at(40.0, 110.0), at(80.0, 110.0), at(100.0, 200.0))],
            fill: None,
            stroke: Some(stroke(3.0, &[])),
        },
        Item::Group {
            area: area(130.0, 130.0, 140.0, 60.0),
            rotation: 20.0,
            flip_horizontal: false,
            flip_vertical: false,
            clip: true,
            items: vec![
                Item::Rect { area: area(130.0, 130.0, 140.0, 60.0), fill: Color::rgb(0xd0, 0xe0, 0xff) },
                line(&fonts, CARLITO, 165.0, "                         Texte tourné et découpé sur le bord"),
            ],
        },
        image("broken", area(20.0, 220.0, 80.0, 60.0)),
    ])
}

#[test]
fn a_page_of_everything_is_a_valid_archive() {
    let png = translucent_png();
    let media = media(&[("svg", SVG), ("png", &png), ("broken", b"\x89PNG broken")]);
    let pages = [text_page(), drawing_page()];
    let options = PdfOptions { archive: true, bookmarks: vec![(1, "Texte".into(), 0), (1, "Dessins".into(), 1)] };
    let bytes = write(&pages, &media, &fonts(), &Default::default(), &options).unwrap();
    let pdf = save("showcase", &bytes);
    poppler("pdfinfo", &[], &pdf);
    poppler("pdffonts", &[], &pdf);
    let text = poppler("pdftotext", &[], &pdf);
    assert!(text.contains("Texte du SVG") && text.contains("Carlito : efficacité, «été» officiel"), "{text}");
    let Ok(validator) = std::env::var("VERAPDF") else {
        eprintln!("skipped: VERAPDF is not set");
        return;
    };
    let out = Command::new(validator).args(["-f", "2b", "--format", "text"]).arg(&pdf).output().unwrap();
    let report = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(report.starts_with("PASS"), "{report}");
}
