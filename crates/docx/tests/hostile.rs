//! Damaged and hostile files give errors, never crashes, hangs or unbounded memory.

// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{minimal, word, zip};
use rt_core::Error;
use std::io::{Cursor, Read};
use std::time::{Duration, Instant};

/// Small deterministic generator: a failure can be replayed from its seed.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|i| {
            let mut entry = archive.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (name, data)
        })
        .collect()
}

/// Positions of the `<` of every tag.
fn tags(xml: &[u8]) -> Vec<usize> {
    xml.iter().enumerate().filter(|(_, b)| **b == b'<').map(|(i, _)| i).collect()
}

/// End of the element that starts at `from`, if it is well formed.
fn element_end(xml: &[u8], from: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut at = from;
    while at < xml.len() {
        let close = at + xml[at..].iter().position(|b| *b == b'>')?;
        if xml[at + 1] == b'/' {
            depth -= 1;
        } else if xml[close - 1] != b'/' && xml[at + 1] != b'?' {
            depth += 1;
        }
        if depth <= 0 {
            return Some(close + 1);
        }
        at = close + 1 + xml[close + 1..].iter().position(|b| *b == b'<')?;
    }
    None
}

const VALUES: &[&str] =
    &["", "0", "-1", "1", "7", "4294967295", "99999999999999999999", "1e308", "NaN", "-9223372036854775808", "rId1", "x"];

/// Changes that keep most of the XML readable, to get deep into the reader.
fn damage_xml(xml: &mut Vec<u8>, random: &mut Random) {
    let starts = tags(xml);
    if starts.is_empty() {
        return;
    }
    let from = starts[random.below(starts.len())];
    match random.below(6) {
        // Another value for an attribute.
        0 | 1 => {
            let quotes: Vec<usize> = xml.iter().enumerate().filter(|(_, b)| **b == b'"').map(|(i, _)| i).collect();
            if quotes.len() >= 2 {
                let pair = random.below(quotes.len() / 2) * 2;
                let value = VALUES[random.below(VALUES.len())];
                xml.splice(quotes[pair] + 1..quotes[pair + 1], value.bytes());
            }
        }
        // An element removed, repeated or moved somewhere else.
        kind @ 2..=4 => {
            let Some(end) = element_end(xml, from) else { return };
            let element = xml[from..end].to_vec();
            if kind == 2 {
                xml.drain(from..end);
            } else {
                if kind == 4 {
                    xml.drain(from..end);
                }
                let starts = tags(xml);
                if let Some(&to) = starts.get(random.below(starts.len())) {
                    xml.splice(to..to, element);
                }
            }
        }
        _ => {
            let at = random.below(xml.len());
            xml[at] = random.below(256) as u8;
        }
    }
}

/// Reading may fail; a document that was read must be writable and readable again.
fn exercise(bytes: &[u8], case: &str) -> bool {
    let Ok(document) = rt_docx::read(bytes) else { return false };
    let written = rt_docx::write(&document).unwrap_or_else(|e| panic!("{case}: cannot write what was read: {e}"));
    if let Err(e) = rt_docx::read(&written) {
        assert!(matches!(e, Error::TooLarge(_)), "{case}: cannot read what was written: {e}");
    }
    true
}

/// Ten thousand, or what `DOCX_HOSTILE_CASES` asks for a longer campaign.
fn cases() -> u64 {
    std::env::var("DOCX_HOSTILE_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(10_000)
}

#[test]
fn ten_thousand_damaged_files_do_no_harm() {
    let seeds: [Vec<u8>; 3] = [word::package(false), word::package(true), include_bytes!("data/libreoffice.docx").to_vec()];
    let parts: Vec<Vec<(String, Vec<u8>)>> = seeds.iter().map(|s| unzip(s)).collect();
    let threads: u64 = 4;
    let readable: usize = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|worker| {
                let (seeds, parts) = (&seeds, &parts);
                scope.spawn(move || {
                    let mut readable = 0;
                    for case in (0..cases()).filter(|c| c % threads == worker) {
                        let mut random = Random(case.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
                        let which = random.below(seeds.len());
                        let bytes = if case % 5 == 0 {
                            let mut bytes = seeds[which].clone();
                            for _ in 0..=random.below(8) {
                                let at = random.below(bytes.len());
                                bytes[at] ^= 1 << random.below(8);
                            }
                            if random.below(4) == 0 {
                                bytes.truncate(random.below(bytes.len()));
                            }
                            bytes
                        } else {
                            let mut parts = parts[which].clone();
                            for _ in 0..=random.below(4) {
                                // The main document is where most of the code is.
                                let main = parts.iter().position(|p| p.0 == "word/document.xml").unwrap();
                                let at = if random.below(2) == 0 { main } else { random.below(parts.len()) };
                                damage_xml(&mut parts[at].1, &mut random);
                            }
                            let borrowed: Vec<(&str, Vec<u8>)> = parts.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
                            zip(&borrowed)
                        };
                        readable += usize::from(exercise(&bytes, &format!("case {case}")));
                    }
                    readable
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap()).sum()
    });
    // The damage must not be so rough that nothing gets past the parser.
    println!("{readable} damaged files still readable");
    assert!(readable > 2000, "{readable}");
}

fn quick(bytes: &[u8], case: &str) {
    let start = Instant::now();
    exercise(bytes, case);
    assert!(start.elapsed() < Duration::from_secs(20), "{case}: {:?}", start.elapsed());
}

#[test]
fn deep_nesting_is_refused_or_survived() {
    let nest = |open: &str, close: &str, n: usize, inner: &str| format!("{}{inner}{}", open.repeat(n), close.repeat(n));
    for n in [20, 60, 120, 250, 100_000] {
        quick(&minimal(&nest("<w:sdt><w:sdtContent>", "</w:sdtContent></w:sdt>", n, "<w:p/>")), "block controls");
        let inline = nest("<w:hyperlink><w:sdt><w:sdtContent>", "</w:sdtContent></w:sdt></w:hyperlink>", n, "<w:r><w:t>x</w:t></w:r>");
        quick(&minimal(&format!("<w:p>{inline}</w:p>")), "inline controls");
        quick(&minimal(&nest("<w:tbl><w:tr><w:tc>", "</w:tc></w:tr></w:tbl>", n, "<w:p/>")), "tables");
        let ins = nest(r#"<w:ins w:author="a">"#, "</w:ins>", n, "<w:r><w:t>x</w:t></w:r>");
        quick(&minimal(&format!("<w:p>{ins}</w:p>")), "revisions");
        let boxes = nest(
            "<w:p><w:r><w:pict><v:shape><v:textbox><w:txbxContent>",
            "</w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>",
            n,
            "<w:p/>",
        );
        quick(&minimal(&boxes), "text boxes");
    }
}

#[test]
fn many_of_anything_stays_fast() {
    let many = |piece: &str| format!("<w:p>{}</w:p>", piece.repeat(20_000));
    let fields = r#"<w:fldSimple w:instr="PAGE"><w:r><w:t>1</w:t></w:r></w:fldSimple>"#;
    quick(&minimal(&many(fields)), "fields");
    let rich = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>X</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>a</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>b</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    quick(&minimal(&many(rich)), "rich fields");
    let marks = r#"<w:bookmarkStart w:id="1" w:name="a"/><w:r><w:t>x</w:t></w:r><w:bookmarkEnd w:id="1"/><w:hyperlink w:anchor="a"><w:r><w:rPr><w:i/></w:rPr><w:t>y</w:t></w:r></w:hyperlink>"#;
    quick(&minimal(&many(marks)), "marks");
    let open: String = (0..20_000)
        .map(|i| format!(r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:bookmarkStart w:id="{i}" w:name="b{i}"/>"#))
        .collect();
    quick(&minimal(&format!("<w:p>{open}</w:p>")), "never closed");
    let cells =
        format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", r#"<w:tc><w:tcPr><w:gridSpan w:val="999999999"/></w:tcPr><w:p/></w:tc>"#.repeat(5000));
    quick(&minimal(&cells), "huge spans");
}

#[test]
fn bombs_and_loops_are_refused_or_bounded() {
    let huge = minimal(&format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", " ".repeat(200 << 20)));
    assert!(huge.len() < 1 << 20);
    assert!(matches!(rt_docx::read(&huge), Err(Error::TooLarge(_))));
    let nodes = minimal(&"<w:p/>".repeat(5_000_000));
    assert!(matches!(rt_docx::read(&nodes), Err(Error::TooLarge(_))));
    assert!(rt_docx::read(b"").is_err() && rt_docx::read(b"PK\x03\x04garbage").is_err());
    assert!(rt_docx::read(&zip(&[("a.txt", b"x".to_vec())])).is_err());
}
