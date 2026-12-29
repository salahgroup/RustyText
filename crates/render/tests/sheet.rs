mod common;

use common::*;
use rt_render::{Image, Renderer};
use std::time::Instant;

pub fn save(image: &Image, name: &str) {
    let path = format!("{}/{name}.png", env!("CARGO_TARGET_TMPDIR"));
    image::save_buffer(&path, &image.pixels, image.width, image.height, image::ColorType::Rgba8).expect("save");
}

#[test]
fn the_test_sheet_is_painted() {
    let (page, media, fonts) = sheet();
    let image = Renderer::default().page(&page, &media, &fonts, 2.0);
    assert_eq!((image.width, image.height), (1191, 1684));
    save(&image, "sheet");
}

#[test]
fn a_dense_page_is_fast_once_cached() {
    let (page, fonts) = dense();
    let mut renderer = Renderer::default();
    let media = MediaMap::new();
    let start = Instant::now();
    renderer.page(&page, &media, &fonts, 2.0);
    let cold = start.elapsed();
    let mut times: Vec<_> = (0..200)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(renderer.page(&page, &media, &fonts, 2.0));
            start.elapsed()
        })
        .collect();
    times.sort();
    let glyphs: usize = page.items.iter().map(|i| if let rt_scene::Item::Glyphs(r) = i { r.glyphs.len() } else { 0 }).sum();
    println!("dense page: {glyphs} glyphs, cold {cold:?}, best {:?}, median {:?}", times[0], times[100]);
}
