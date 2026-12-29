//! Damaged files by the hundred: an error or a gray frame, never a crash. The damage is the same at every run.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use rt_scene::{FontId, FontSource, Item};
use std::sync::Arc;

struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }

    /// A few bytes changed, or the end cut off.
    fn damage(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut out = bytes.to_vec();
        if self.next(8) == 0 {
            out.truncate(self.next(out.len()));
            return out;
        }
        // Headers and tables are at the start: that is where parsers are caught out.
        let reach = if self.next(2) == 0 { out.len().min(600) } else { out.len() };
        for _ in 0..=self.next(8) {
            let at = self.next(reach);
            if let Some(byte) = out.get_mut(at) {
                *byte = [0, 0xFF, 0x7F, 0x80, self.next(256) as u8][self.next(5)];
            }
        }
        out
    }
}

struct One(Arc<Vec<u8>>);

impl FontSource for One {
    fn font(&self, id: FontId) -> Option<(Arc<Vec<u8>>, u32)> {
        (id.0 == 0).then(|| (self.0.clone(), 0))
    }
    fn files(&self) -> Vec<(Arc<Vec<u8>>, u32)> {
        vec![(self.0.clone(), 0)]
    }
}

#[test]
fn damaged_pictures() {
    let flat = DynamicImage::ImageRgb8(RgbImage::from_fn(24, 24, |x, y| Rgb([x as u8 * 10, y as u8 * 10, 3])));
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><defs><clipPath id="c"><rect width="30" height="30"/></clipPath>
<linearGradient id="g"><stop offset="0"/><stop offset="1" stop-color="red"/></linearGradient><filter id="f"><feGaussianBlur stdDeviation="3"/></filter></defs>
<g clip-path="url(#c)" filter="url(#f)" transform="rotate(10)"><path d="M0 0L40 0C40 40 20 20 0 40Z" fill="url(#g)" stroke="blue"/></g></svg>"##;
    let mut originals = vec![svg.to_vec()];
    for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP, ImageFormat::Bmp, ImageFormat::Tiff] {
        let mut out = std::io::Cursor::new(Vec::new());
        flat.write_to(&mut out, format).unwrap();
        originals.push(out.into_inner());
    }
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    for round in 0..150 {
        let damaged: Vec<_> = originals.iter().map(|o| random.damage(o)).collect();
        let names: Vec<String> = (0..damaged.len()).map(|i| i.to_string()).collect();
        let entries: Vec<(&str, &[u8])> = names.iter().zip(&damaged).map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        let items: Vec<Item> = names.iter().map(|n| image(n, area(10.0, 10.0, 100.0, 100.0))).collect();
        let pdf = export(&[page(items)], &media(&entries), round % 2 == 0);
        assert!(pdf.starts_with(b"%PDF"), "round {round}");
    }
}

#[test]
fn damaged_fonts() {
    let good = fonts();
    let mut originals = vec![good.font(CARLITO).unwrap().0];
    originals.extend(good.font(CFF).map(|f| f.0));
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    let mut written = 0;
    for round in 0..300 {
        let original = &originals[round % originals.len()];
        let source = One(Arc::new(random.damage(original)));
        let mut text = run(&good, CARLITO, 12.0, at(10.0, 20.0), "Damaged font, é fi");
        text.font = FontId(0);
        let pages = [page(vec![Item::Glyphs(text)])];
        let result = rt_pdf::write(&pages, &Default::default(), &source, &Default::default(), &Default::default());
        written += usize::from(result.is_ok());
    }
    assert!(written > 0);
}
