//! Files made by other programs: the pictures shipped with LibreOffice, when the reference copy is there.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use rt_scene::Item;
use std::path::Path;

/// The installation of `$SOFFICE`, which is its `program/soffice`.
fn office() -> std::path::PathBuf {
    let soffice = std::env::var_os("SOFFICE").map(std::path::PathBuf::from).unwrap_or_default();
    soffice.ancestors().nth(2).map(Path::to_path_buf).unwrap_or_default()
}

#[test]
fn pictures_of_another_program_are_drawn() {
    let files = [
        "share/gallery/backgrounds/coffee.jpg",
        "share/gallery/backgrounds/parchment-paper.jpg",
        "share/gallery/backgrounds/zebra.png",
        "share/tipoftheday/formdocuments.png",
        "share/gallery/bigapple.gif",
        "program/shell/about.svg",
        "help/media/helpimg/sdraw/dimension01.svg",
        "help/media/icon-themes/res/tipoftheday_c.svg",
        "help/media/icon-themes/sw/res/image-example.svg",
        "share/gallery/bullets/pin-blue.svg",
    ];
    let loaded: Vec<(&str, Vec<u8>)> = files.iter().filter_map(|f| Some((*f, std::fs::read(office().join(f)).ok()?))).collect();
    if loaded.is_empty() {
        eprintln!("skipped: no LibreOffice reference");
        return;
    }
    let entries: Vec<(&str, &[u8])> = loaded.iter().map(|(n, b)| (*n, b.as_slice())).collect();
    let items: Vec<Item> = entries
        .iter()
        .enumerate()
        .map(|(i, (name, _))| image(name, area(10.0 + 145.0 * (i % 2) as f64, 8.0 + 58.0 * (i / 2) as f64, 135.0, 52.0)))
        .collect();
    let media = media(&entries);
    for archive in [false, true] {
        let pdf = save(if archive { "real-archive" } else { "real" }, &export(&[page(items.clone())], &media, archive));
        poppler("pdffonts", &[], &pdf);
        let picture = render("real", &pdf);
        for (i, (name, _)) in entries.iter().enumerate() {
            let (x, y) = (10 + 145 * (i % 2) as u32, 8 + 58 * (i / 2) as u32);
            // A gray frame has one colour inside; a picture has several.
            let colours: std::collections::HashSet<_> =
                (x + 2..x + 133).flat_map(|x| (y + 2..y + 50).map(move |y| (x, y))).map(|(x, y)| picture.get_pixel(x, y).0).collect();
            assert!(colours.len() > 3, "{name} is not drawn");
        }
    }
}

#[test]
fn a_cmyk_jpeg_is_copied_but_converted_for_archives() {
    // 32 x 32 pixels of full magenta and yellow, so red.
    let jpg = include_bytes!("data/cmyk.jpg").to_vec();
    let media = media(&[("c", &jpg)]);
    let pages = [page(vec![image("c", area(10.0, 10.0, 100.0, 100.0))])];
    for archive in [false, true] {
        let bytes = export(&pages, &media, archive);
        assert_eq!(bytes.windows(jpg.len()).any(|w| w == jpg), !archive);
        let pixel = render("cmyk", &save(if archive { "cmyk-archive" } else { "cmyk" }, &bytes)).get_pixel(60, 60).0;
        assert!(pixel[0] > 180 && pixel[1] < 80 && pixel[2] < 80, "archive={archive}: {pixel:?}");
    }
}
