//! Damaged and hostile files give an error or a document, never a crash, a hang or unbounded memory.

use rt_core::Error;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const RICH: &[u8] = include_bytes!("data/rich.odt");
const PROTECTED: &[u8] = include_bytes!("data/encrypted-aes-cbc.odt");

/// Small deterministic generator, so that a failure can be replayed.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

fn members(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let Ok(mut zip) = ZipArchive::new(Cursor::new(bytes)) else { return Vec::new() };
    (0..zip.len())
        .filter_map(|i| {
            let mut file = zip.by_index(i).ok()?;
            let name = file.name().ok()?.into_owned();
            let mut data = Vec::new();
            file.read_to_end(&mut data).ok()?;
            Some((name, data))
        })
        .collect()
}

fn pack(members: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in members {
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        if zip.start_file(name.as_str(), options).is_ok() {
            let _ = zip.write_all(data);
        }
    }
    zip.finish().map(Cursor::into_inner).unwrap_or_default()
}

/// Values that are likely to break arithmetic or allocation.
const NASTY: &[&str] = &[
    "",
    "-1",
    "0",
    "4294967296",
    "99999999999999999999",
    "1e308cm",
    "-9999999cm",
    "NaN",
    "100000%",
    "\u{FFFC}",
    "é",
    "../..",
    "%10%1",
    "rotate (1e999) translate (1cm)",
    "rect(9cm,9cm,9cm,9cm)",
];

/// Changes the XML in ways that keep it mostly well formed, to reach the code behind the parser.
fn damage_xml(xml: &mut Vec<u8>, random: &mut Random) {
    let text = String::from_utf8_lossy(xml).into_owned();
    let quotes: Vec<usize> = text.match_indices("=\"").map(|m| m.0 + 2).collect();
    let tags: Vec<usize> = text.match_indices('<').map(|m| m.0).collect();
    let mut out = text.clone();
    match random.below(5) {
        // Another value for an attribute.
        0 | 1 => {
            if let Some(&start) = quotes.get(random.below(quotes.len()))
                && let Some(len) = text[start..].find('"')
            {
                out.replace_range(start..start + len, NASTY[random.below(NASTY.len())]);
            }
        }
        // A piece copied somewhere else, or removed.
        2 => {
            if tags.len() > 2 {
                let from = tags[random.below(tags.len())];
                let to = tags[random.below(tags.len())];
                let (a, b) = (from.min(to), from.max(to));
                let piece = text[a..text.floor_char_boundary(b.min(a + 4000))].to_owned();
                out.insert_str(tags[random.below(tags.len())], &piece);
            }
        }
        3 => {
            if tags.len() > 2 {
                let from = random.below(tags.len() - 1);
                out.replace_range(tags[from]..tags[from + 1], "");
            }
        }
        // Raw bytes, which the parser must refuse or survive.
        _ => {
            *xml = out.into_bytes();
            for _ in 0..=random.below(8) {
                let at = random.below(xml.len());
                if let Some(byte) = xml.get_mut(at) {
                    *byte = random.below(256) as u8;
                }
            }
            return;
        }
    }
    *xml = out.into_bytes();
}

#[test]
fn ten_thousand_damaged_files_do_not_crash() {
    let rich = members(RICH);
    let flat = rt_odf::read(RICH).and_then(|d| rt_odf::write_flat(&d)).unwrap_or_default();
    assert!(!rich.is_empty() && !flat.is_empty());
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut read = 0;
    for i in 0..10_000 {
        let bytes = match i % 10 {
            // The archive itself.
            0 => {
                let mut bytes = RICH.to_vec();
                for _ in 0..=random.below(20) {
                    let at = random.below(bytes.len());
                    bytes[at] ^= 1 << random.below(8);
                }
                bytes.truncate(random.below(bytes.len() * 4));
                bytes
            }
            1..=3 => {
                let mut bytes = flat.clone();
                damage_xml(&mut bytes, &mut random);
                bytes
            }
            _ => {
                let mut parts = rich.clone();
                let names = ["content.xml", "content.xml", "content.xml", "styles.xml", "meta.xml", "settings.xml"];
                let wanted = names[random.below(names.len())];
                for (name, data) in &mut parts {
                    if name == wanted {
                        for _ in 0..=random.below(3) {
                            damage_xml(data, &mut random)
                        }
                    }
                }
                pack(&parts)
            }
        };
        if let Ok(document) = rt_odf::read(&bytes) {
            read += 1;
            // What was accepted can be written again, and read.
            if i % 7 == 0 {
                let written = rt_odf::write(&document).and_then(|w| rt_odf::read(&w));
                assert!(written.is_ok(), "case {i}: {:?}", written.err());
            }
        }
    }
    assert!(read > 1000, "only {read} damaged files were still readable: the damage is too coarse");
}

#[test]
fn damaged_manifests_do_not_crash() {
    let parts = members(PROTECTED);
    let mut random = Random(7);
    // Few rounds: every accepted one derives keys.
    for _ in 0..25 {
        let mut parts = parts.clone();
        for (name, data) in &mut parts {
            if name == "META-INF/manifest.xml" {
                damage_xml(data, &mut random)
            }
        }
        let _ = rt_odf::read_with_password(&pack(&parts), "secret");
    }
}

fn document(body: &str) -> Vec<u8> {
    format!(
        "<office:document xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
         xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\"><office:body><office:text>{body}</office:text></office:body></office:document>"
    )
    .into_bytes()
}

#[test]
fn a_few_bytes_cannot_ask_for_much_memory() {
    let spaces = document(&"<text:p><text:s text:c=\"999999999\"/></text:p>".repeat(3));
    assert!(matches!(rt_odf::read(&spaces), Err(Error::TooLarge(_))));
    let cell = "<table:table-cell table:number-columns-repeated=\"1000000000\"/>";
    let row = format!("<table:table-row table:number-rows-repeated=\"1000000000\">{cell}</table:table-row>");
    let table = document(&format!("<table:table>{row}</table:table>"));
    assert!(matches!(rt_odf::read(&table), Err(Error::TooLarge(_))));
}

#[test]
fn deep_nesting_and_entities_are_refused() {
    let depth = 100_000;
    let lists = document(&("<text:list><text:list-item>".repeat(depth) + &"</text:list-item></text:list>".repeat(depth)));
    assert!(matches!(rt_odf::read(&lists), Err(Error::TooLarge(_))));
    let bomb = b"<!DOCTYPE d [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;\">]><d>&b;</d>";
    assert!(matches!(rt_odf::read(bomb), Err(Error::Invalid { .. })));
}

#[test]
fn a_zip_bomb_is_refused() {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    assert!(zip.start_file("content.xml", SimpleFileOptions::default()).is_ok());
    let chunk = vec![b' '; 1 << 20];
    assert!((0..200).all(|_| zip.write_all(&chunk).is_ok()));
    let bytes = zip.finish().map(Cursor::into_inner).unwrap_or_default();
    assert!(bytes.len() < 1 << 20);
    assert!(matches!(rt_odf::read(&bytes), Err(Error::TooLarge(_))));
}
