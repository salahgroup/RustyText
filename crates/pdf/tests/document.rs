//! Links, outline, information, PDF/A and speed.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use rt_core::Language;
use rt_document::Metadata;
use rt_pdf::{PdfOptions, write_in_language};
use rt_scene::{Link, LinkTarget, Page};
use std::sync::Arc;

fn linked_page() -> Arc<Page> {
    let fonts = fonts();
    let mut page = (*page(vec![line(&fonts, CARLITO, 40.0, "Voir le site et la page deux")])).clone();
    page.links = vec![
        Link { area: area(40.0, 28.0, 100.0, 16.0), target: LinkTarget::Url("https://example.org/été".into()) },
        Link { area: area(150.0, 28.0, 60.0, 16.0), target: LinkTarget::Page { index: 1, at: at(0.0, 100.0) } },
        Link { area: area(150.0, 50.0, 60.0, 16.0), target: LinkTarget::Page { index: 7, at: at(0.0, 0.0) } },
    ];
    Arc::new(page)
}

fn information() -> Metadata {
    Metadata {
        title: "Rapport d'été".into(),
        subject: "Essai".into(),
        author: "Zoé Martin".into(),
        keywords: vec!["un".into(), "deux".into()],
        created: "2026-03-09T14:05:07Z".into(),
        ..Metadata::default()
    }
}

fn exported(archive: bool) -> Vec<u8> {
    let bookmarks = vec![(2, "Avant".into(), 0), (1, "Chapitre été".into(), 0), (2, "Partie".into(), 1), (1, "Hors pages".into(), 9)];
    let pages = [linked_page(), page(Vec::new())];
    let options = PdfOptions { archive, bookmarks };
    write_in_language(&pages, &Default::default(), &fonts(), &information(), &options, Some(&Language("fr-FR".into()))).unwrap()
}

#[test]
fn information_links_and_outline_are_written() {
    let bytes = exported(false);
    let pdf = save("document", &bytes);
    let info = poppler("pdfinfo", &["-isodates"], &pdf);
    for expected in ["Rapport d'été", "Essai", "Zoé Martin", "un, deux", "RustyText", "2026-03-09T14:05:07Z"] {
        assert!(info.contains(expected), "{expected}: {info}");
    }
    let urls = poppler("pdfinfo", &["-url"], &pdf);
    assert!(urls.contains("https://example.org/%C3%A9t%C3%A9"), "{urls}");
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    assert!(has(b"/Lang(fr-FR)"));
    assert!(has(b"/Outlines"));
    assert_eq!(bytes.windows(13).filter(|w| *w == b"/Subtype/Link").count(), 2);
}

#[test]
fn archives_declare_pdf_a_2b() {
    let bytes = exported(true);
    let pdf = save("archive", &bytes);
    poppler("pdffonts", &[], &pdf);
    let xmp = poppler("pdfinfo", &["-meta"], &pdf);
    assert!(xmp.contains("<pdfaid:part>2</pdfaid:part>") && xmp.contains("<pdfaid:conformance>B</pdfaid:conformance>"), "{xmp}");
    assert!(bytes.windows(13).any(|w| w == b"OutputIntents"));
}

#[test]
fn no_pages_still_gives_a_file() {
    let pdf = save("empty", &export(&[], &Default::default(), true));
    assert!(poppler("pdfinfo", &[], &pdf).contains("Pages:           1"));
}

/// The target is for an optimised build: `cargo test --release -p rt-pdf -- --ignored`.
#[test]
#[ignore = "timing"]
fn five_hundred_pages_of_text_are_fast() {
    let fonts = fonts();
    let words = "Le vif renard brun saute par-dessus le chien paresseux et officiel, puis rentre à la maison.";
    let pages: Vec<_> = (0..500)
        .map(|p| {
            page(
                (0..50)
                    .map(|l| {
                        let text = format!("{p}.{l} {words}");
                        rt_scene::Item::Glyphs(run(
                            &fonts,
                            if l % 10 == 0 { SERIF } else { CARLITO },
                            5.0,
                            at(20.0, 20.0 + 5.5 * f64::from(l)),
                            &text,
                        ))
                    })
                    .collect(),
            )
        })
        .collect();
    for archive in [false, true] {
        let (start, cpu) = (std::time::Instant::now(), cpu_time());
        let bytes = export(&pages, &Default::default(), archive);
        let (elapsed, cpu) = (start.elapsed(), cpu_time().zip(cpu).map(|(after, before)| after - before));
        println!("archive={archive}: {elapsed:?} elapsed, {cpu:?} of processor, {} bytes", bytes.len());
        save("big", &bytes);
        // The export runs on one thread: its processor time is its duration on a machine that is not shared.
        let spent = cpu.unwrap_or(elapsed);
        assert!(spent.as_secs_f64() < 1.5, "{spent:?}");
    }
}

/// Time this thread has spent on a processor, where Linux tells.
fn cpu_time() -> Option<std::time::Duration> {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    Some(std::time::Duration::from_nanos(stat.split(' ').next()?.parse().ok()?))
}
