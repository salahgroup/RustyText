//! Text must come out of the file exactly as it went in.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use rt_scene::Glyph;
use rt_scene::Item;

fn words(text: &str) -> Vec<&str> {
    // Poppler marks the direction of right-to-left words.
    text.split_whitespace().map(|w| w.trim_matches(['\u{202a}', '\u{202b}', '\u{202c}'])).collect()
}

#[test]
fn text_is_copied_exactly() {
    let fonts = fonts();
    let lines = [
        "Les officiels : œuvre, «été» 1 234,56 € !",
        "office affluent fi fl ffi ffl Th",
        "Τα ελληνικά και русский текст",
        "Accents combinés : e\u{301}te\u{301}",
    ];
    let items = lines.iter().enumerate().map(|(i, t)| line(&fonts, CARLITO, 40.0 + 24.0 * i as f64, t)).collect();
    let pdf = save("latin", &export(&[page(items)], &Default::default(), false));
    let text = poppler("pdftotext", &[], &pdf);
    assert_eq!(text.lines().filter(|l| !l.trim().is_empty()).map(str::trim_end).collect::<Vec<_>>(), lines);
}

#[test]
fn right_to_left_and_combined_text_is_copied() {
    let fonts = fonts();
    let lines = ["שלום עולם", "العربية", "مرحبا بالعالم"];
    let items = lines.iter().enumerate().map(|(i, t)| line(&fonts, DEJAVU, 40.0 + 30.0 * i as f64, t)).collect();
    let pdf = save("rtl", &export(&[page(items)], &Default::default(), false));
    let text = poppler("pdftotext", &[], &pdf);
    assert_eq!(words(&text), lines.iter().flat_map(|l| l.split(' ')).collect::<Vec<_>>(), "{text:?}");
}

/// Poppler reverses the two letters of this ligature, as it does for LibreOffice files: the map itself is checked.
#[test]
fn a_right_to_left_ligature_maps_to_its_letters_in_reading_order() {
    let fonts = fonts();
    let bytes = export(&[page(vec![line(&fonts, DEJAVU, 40.0, "\u{644}\u{627}")])], &Default::default(), false);
    assert!(streams(&bytes).iter().any(|s| s.contains("<06440627>")));
}

#[test]
fn fonts_are_embedded_as_subsets_with_their_characters() {
    let fonts = fonts();
    let mut items = vec![line(&fonts, CARLITO, 40.0, "Carlito"), line(&fonts, SERIF, 70.0, "Serif")];
    let cff = rt_scene::FontSource::font(&fonts, CFF).is_some();
    if cff {
        items.push(line(&fonts, CFF, 100.0, "Police CFF : éàç fi"));
    }
    let bytes = export(&[page(items)], &Default::default(), false);
    assert!(bytes.len() < 60_000, "{} bytes", bytes.len());
    let pdf = save("fonts", &bytes);
    let report = poppler("pdffonts", &[], &pdf);
    let rows: Vec<&str> = report.lines().skip(2).collect();
    assert_eq!(rows.len(), if cff { 3 } else { 2 }, "{report}");
    // Columns "emb sub uni".
    assert!(rows.iter().all(|r| r.contains("yes yes yes")), "{report}");
    assert!(!cff || report.contains("CID Type 0C"), "{report}");
    if cff {
        assert!(poppler("pdftotext", &[], &pdf).contains("Police CFF : éàç fi"));
    }
}

#[test]
fn faked_and_stretched_runs_stay_single_text() {
    let fonts = fonts();
    let styled = |y, change: &dyn Fn(&mut rt_scene::GlyphRun), text| {
        let mut run = run(&fonts, CARLITO, 24.0, at(40.0, y), text);
        change(&mut run);
        Item::Glyphs(run)
    };
    let items = vec![
        styled(50.0, &|r| r.fake_bold = true, "Faux gras"),
        styled(90.0, &|r| r.fake_italic = true, "Faux italique"),
        styled(
            130.0,
            &|r| {
                r.fake_bold = true;
                r.color.a = 120;
            },
            "Gras pâle",
        ),
        styled(
            170.0,
            &|r| {
                // The layout gives final positions; the scale widens the shapes.
                r.scale = 1.5;
                r.glyphs = r.glyphs.iter().map(|g| Glyph { x: g.x.scale(1.5), advance: g.advance.scale(1.5), ..*g }).collect();
            },
            "Étiré",
        ),
    ];
    let pdf = save("styles", &export(&[page(items)], &Default::default(), false));
    let text = poppler("pdftotext", &[], &pdf);
    assert_eq!(words(&text), ["Faux", "gras", "Faux", "italique", "Gras", "pâle", "Étiré"]);
    let picture = render("styles", &pdf);
    let right = |y0: u32, y1: u32| (0..300).rev().find(|&x| (y0..y1).any(|y| picture.get_pixel(x, y).0[0] < 128)).unwrap();
    let plain = run(&fonts, CARLITO, 24.0, at(40.0, 0.0), "Étiré").glyphs.iter().map(|g| g.advance.to_pt()).sum::<f64>();
    assert!((f64::from(right(150, 180)) - (40.0 + 1.5 * plain)).abs() < 3.0, "{} {plain}", right(150, 180));
}

#[test]
fn the_missing_glyph_does_not_break_archives() {
    let fonts = fonts();
    let pages = [page(vec![line(&fonts, CARLITO, 40.0, "avant \u{4e00} après"), line(&fonts, CARLITO, 70.0, "\u{4e8c}\u{4e09}")])];
    for archive in [false, true] {
        let pdf = save("notdef", &export(&pages, &Default::default(), archive));
        let text = poppler("pdftotext", &[], &pdf);
        assert!(text.contains("avant") && text.contains("après"), "{text:?}");
        // An archive may not name the missing glyph at all.
        assert_eq!(text.contains('\u{4e00}'), !archive, "{text:?}");
        assert!(!text.contains('\u{fffd}'), "{text:?}");
    }
}

#[test]
fn hostile_runs_do_not_crash() {
    let fonts = fonts();
    let mut wild = run(&fonts, CARLITO, 14.0, at(40.0, 40.0), "abc");
    let mut glyphs = wild.glyphs.to_vec();
    glyphs[0].id = u16::MAX;
    glyphs[1].cluster = u32::MAX;
    glyphs[2].x = rt_core::Length(i64::MAX);
    wild.glyphs = glyphs.into();
    wild.scale = f64::NAN;
    wild.size = rt_core::Length(i64::MAX);
    let mut empty = wild.clone();
    empty.text = "".into();
    let pdf = export(&[page(vec![Item::Glyphs(wild.clone()), Item::Glyphs(empty)])], &Default::default(), true);
    assert!(pdf.starts_with(b"%PDF"));
    wild.font = rt_scene::FontId(99);
    let error = rt_pdf::write(&[page(vec![Item::Glyphs(wild)])], &Default::default(), &fonts, &Default::default(), &Default::default());
    assert!(matches!(error, Err(rt_core::Error::Invalid { .. })));
}
