//! Colour tables written by hand into a bundled font, plus the emoji font of the system when present.

mod common;

use common::*;
use rt_core::{Color, Length, Size};
use rt_render::{Image, Renderer};
use rt_scene::{Item, Page};
use std::sync::Arc;
use write_fonts::FontBuilder;
use write_fonts::read::{FontRef, types::Tag};

fn be(values: &[(usize, u64)]) -> Vec<u8> {
    values.iter().flat_map(|&(size, v)| v.to_be_bytes()[8 - size..].to_vec()).collect()
}

fn with_tables(tables: &[(&[u8; 4], Vec<u8>)]) -> Fonts {
    let base = fonts().0[SANS.0 as usize].clone();
    let mut builder = FontBuilder::new();
    for (tag, data) in tables {
        builder.add_raw(Tag::new(tag), data.clone());
    }
    builder.copy_missing_tables(FontRef::new(&base).expect("test data"));
    Fonts(vec![Arc::new(builder.build())])
}

/// One palette: red, then blue (records are blue, green, red, alpha).
fn cpal() -> Vec<u8> {
    be(&[(2, 0), (2, 2), (2, 1), (2, 2), (4, 14), (2, 0), (4, 0x0000_ffff), (4, 0xff00_00ff)])
}

fn square_glyph(fonts: &Fonts) -> u16 {
    run(fonts, FontId0, 10.0, 0.0, 0.0, "█").glyphs[0].id
}

#[allow(non_upper_case_globals)]
const FontId0: rt_scene::FontId = rt_scene::FontId(0);

fn show(fonts: &Fonts, text: &str) -> Image {
    let mut page = Page::new(Size::new(Length::pt(100.0), Length::pt(100.0)));
    let mut glyphs = run(fonts, FontId0, 80.0, 10.0, 80.0, text);
    glyphs.color = Color::rgb(0, 255, 0);
    page.items.push(Item::Glyphs(glyphs));
    Renderer::default().page(&page, &MediaMap::new(), fonts, 1.0)
}

fn count(image: &Image, wanted: impl Fn(&[u8]) -> bool) -> usize {
    image.pixels.as_chunks::<4>().0.iter().filter(|p| wanted(p.as_slice())).count()
}

fn glyph_of(c: &str) -> u16 {
    run(&fonts(), SANS, 10.0, 0.0, 0.0, c).glyphs[0].id
}

#[test]
fn layers_of_colr_version_0_take_the_palette_and_the_text_colour() {
    let (base, bar) = (u64::from(glyph_of("A")), u64::from(glyph_of("I")));
    // Glyph "A" becomes a red "█" covered by an "I" in the colour of the text.
    let block = u64::from(square_glyph(&fonts_with_block()));
    let colr = be(&[(2, 0), (2, 1), (4, 14), (4, 20), (2, 2), (2, base), (2, 0), (2, 2), (2, block), (2, 0), (2, bar), (2, 0xffff)]);
    let image = show(&with_tables(&[(b"COLR", colr), (b"CPAL", cpal())]), "A");
    assert!(count(&image, |p| p[..3] == [255, 0, 0]) > 500, "the palette layer");
    assert!(count(&image, |p| p[..3] == [0, 255, 0]) > 100, "the layer in the text colour");
}

fn fonts_with_block() -> Fonts {
    Fonts(vec![fonts().0[SANS.0 as usize].clone()])
}

#[test]
fn a_gradient_of_colr_version_1_is_painted() {
    let (base, block) = (u64::from(glyph_of("A")), u64::from(square_glyph(&fonts_with_block())));
    let mut colr = be(&[(2, 1), (2, 0), (4, 0), (4, 0), (2, 0), (4, 34), (4, 0), (4, 0), (4, 0), (4, 0)]);
    colr.extend(be(&[(4, 1), (2, base), (4, 10)]));
    // PaintGlyph, then PaintLinearGradient from left (red) to right (blue).
    colr.extend(be(&[(1, 10), (3, 6), (2, block)]));
    colr.extend(be(&[(1, 4), (3, 16), (2, 0), (2, 0), (2, 1400), (2, 0), (2, 0), (2, 100)]));
    colr.extend(be(&[(1, 0), (2, 2), (2, 0), (2, 0), (2, 0x4000), (2, 0x4000), (2, 1), (2, 0x4000)]));
    let image = show(&with_tables(&[(b"COLR", colr), (b"CPAL", cpal())]), "A");
    assert!(count(&image, |p| p[0] > 180 && p[2] < 80 && p[1] < 40) > 100, "red end");
    assert!(count(&image, |p| p[2] > 180 && p[0] < 80 && p[1] < 40) > 100, "blue end");
}

#[test]
fn an_svg_glyph_is_drawn_in_the_em_square() {
    let base = glyph_of("A");
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg"><g id="glyph{base}"><rect x="0" y="-1500" width="1000" height="1500" fill="#ff00ff"/></g></svg>"##
    );
    let mut table = be(&[(2, 0), (4, 10), (4, 0), (2, 1), (2, base.into()), (2, base.into()), (4, 14), (4, svg.len() as u64)]);
    table.extend(svg.as_bytes());
    let image = show(&with_tables(&[(b"SVG ", table)]), "A");
    let magenta = count(&image, |p| p[..3] == [255, 0, 255]);
    assert!((1800..2400).contains(&magenta), "{magenta}");
}

#[test]
fn a_damaged_colour_table_does_not_stop_the_page() {
    for cut in [2, 8, 14, 20, 30] {
        let mut colr = be(&[(2, 1), (2, 0), (4, 0), (4, 0), (2, 0), (4, 34), (4, 0), (4, 0), (4, 0), (4, 0)]);
        colr.truncate(cut);
        show(&with_tables(&[(b"COLR", colr), (b"CPAL", cpal())]), "A");
    }
}

#[test]
fn a_paint_that_refers_to_itself_ends() {
    let base = u64::from(glyph_of("A"));
    let mut colr = be(&[(2, 1), (2, 0), (4, 0), (4, 0), (2, 0), (4, 34), (4, 0), (4, 0), (4, 0), (4, 0)]);
    colr.extend(be(&[(4, 1), (2, base), (4, 10)]));
    // PaintColrGlyph naming the glyph that holds it.
    colr.extend(be(&[(1, 11), (2, base)]));
    show(&with_tables(&[(b"COLR", colr), (b"CPAL", cpal())]), "A");
}

#[test]
fn system_emoji_are_in_colour() {
    let all = fonts();
    if all.0.len() <= EMOJI.0 as usize {
        eprintln!("skipped: no emoji font on this system");
        return;
    }
    let mut page = Page::new(Size::new(Length::pt(100.0), Length::pt(100.0)));
    page.items.push(Item::Glyphs(run(&all, EMOJI, 60.0, 10.0, 70.0, "😀")));
    let image = Renderer::default().page(&page, &MediaMap::new(), &all, 1.0);
    let yellow = count(&image, |p| p[0] > 200 && p[1] > 150 && p[2] < 100);
    assert!(yellow > 1000, "{yellow}");
}
