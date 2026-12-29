//! Damaged and random input: every reader answers, and what it builds is sound.

#![allow(clippy::panic)] // A test fails by panicking.

use rt_document::{Block, Document};
use rt_textformats::{html, markdown, rtf, text};
use std::sync::Arc;
use std::time::{Duration, Instant};

type Reader = fn(&[u8]) -> rt_core::Result<Document>;

/// A small repeatable generator: a failure can be replayed.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

const RTF: &str = "{\\rtf1\\ansi\\ansicpg932{\\fonttbl{\\f0\\fcharset128 A;}}{\\colortbl;\\red1\\green2\\blue3;}{\\stylesheet{\\s1\\sbasedon0 heading 1;}}\
{\\*\\listtable{\\list{\\listlevel\\levelnfc0{\\leveltext\\'02\\'00.;}}\\listid1}}{\\*\\listoverridetable{\\listoverride\\listid1\\ls1}}\
\\sectd{\\header h\\par}\\pard\\s1\\ls1 a{\\footnote b}\\u233?\\par\\trowd\\clvmgf\\cellx100\\cellx900\\intbl a\\cell\\itap2 c\\nestcell\
{\\*\\nesttableprops\\trowd\\cellx50\\nestrow}\\cell\\row{\\field{\\*\\fldinst HYPERLINK \"u\"}{\\fldrslt x}}{\\pict\\pngblip\\picwgoal10 89504e47}\
{\\*\\bkmkstart m}{\\*\\atrfstart 1}{\\*\\annotation{\\*\\atnref 1}n}\\sect\\sectd\\cols2 z\\par}";

const HTML: &str = "<style>p.a > b { color: red; margin: 1pt 2em }</style><h1 id=t>T</h1><p class=a style='mso-list:l0 level1 lfo1'><b>x</b>\
<a href=#t>y</a><ul><li><ol start=4><li>z</ol></ul><table border=1><tr><td rowspan=999999 colspan=999999>c<td>d<tr><td>e</table>\
<a class=sdfootnoteanc href=#sdfootnote1sym>1</a><div id=sdfootnote1>n</div><img src=data:image/png;base64,iVBORw0KGgo= width=1e99>";

const MARKDOWN: &str = "---\ntitle: t\n---\n# T\n\n> - [x] a[^1]\n>   1. b\n\n| a | b |\n|---|--:|\n| **c** | ![i](data:image/png;base64,iVBORw0KGgo=) |\n\n\
```\nx\n```\n<div>h</div>\n\n[^1]: n\n\n    m\n";

/// Cuts, repeats, flips and splices pieces of a valid file.
fn damage(seed: &str, random: &mut Random) -> Vec<u8> {
    const PIECES: [&str; 16] =
        ["{", "}", "\\", "<", ">", "\"", "-999999999", "\\bin99", "<table>", "</p>", "\u{fffc}", "\0", "\\u-1?", "[^", "|", "`"];
    let mut bytes = seed.as_bytes().to_vec();
    for _ in 0..1 + random.below(12) {
        let at = random.below(bytes.len());
        match random.below(5) {
            0 => bytes.truncate(at.max(8)),
            1 => drop(bytes.splice(at..at, PIECES[random.below(PIECES.len())].bytes())),
            2 => {
                if let Some(b) = bytes.get_mut(at) {
                    *b = random.below(256) as u8;
                }
            }
            3 => {
                let end = (at + random.below(40)).min(bytes.len());
                let copy = bytes[at..end].to_vec();
                let to = random.below(bytes.len());
                drop(bytes.splice(to..to, copy));
            }
            _ => drop(bytes.drain(at..(at + random.below(20)).min(bytes.len()))),
        }
    }
    bytes
}

/// The invariants of the document model, for every paragraph reached.
fn check(doc: &Document) {
    fn blocks(doc: &Document, list: &[Arc<Block>]) {
        assert!(matches!(list.last().map(|b| &**b), Some(Block::Paragraph(_))), "a container ends with a paragraph");
        for block in list {
            match &**block {
                Block::Paragraph(p) => {
                    assert_eq!(p.runs.iter().map(|r| r.len).sum::<usize>(), p.text.len(), "{p:?}");
                    assert!(p.runs.iter().all(|r| r.len > 0));
                    assert!(p.runs_with_ranges().all(|(r, _)| p.text.get(r).is_some()));
                    assert_eq!(p.text.matches('\u{fffc}').count(), p.inlines.len());
                    assert!(p.marks.iter().all(|m| m.range.start <= m.range.end && p.text.get(m.range.clone()).is_some()), "{p:?}");
                    assert!(p.list.is_none_or(|l| l.list.0 == 0 || doc.lists.contains_key(&l.list)));
                }
                Block::Table(t) => {
                    for row in &t.rows {
                        assert_eq!(row.cells.iter().map(|c| usize::from(c.span)).sum::<usize>(), t.grid.len(), "{row:?}");
                        row.cells.iter().for_each(|c| blocks(doc, &c.blocks));
                    }
                }
            }
        }
    }
    doc.sections.iter().for_each(|s| blocks(doc, &s.blocks));
    doc.notes.values().for_each(|n| blocks(doc, &n.blocks));
}

fn every_writer(doc: &Document) {
    assert!(rtf::write(doc).is_ok() && html::write(doc).is_ok() && markdown::write(doc).is_ok() && text::write(doc).is_ok());
}

fn feed(name: &str, seed: &str, read: Reader) {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for round in 0..4000 {
        let input = damage(seed, &mut random);
        let start = Instant::now();
        if let Ok(doc) = read(&input) {
            check(&doc);
            every_writer(&doc);
        }
        assert!(start.elapsed() < Duration::from_secs(5), "{name} round {round} is too slow");
    }
}

#[test]
fn damaged_rtf() {
    feed("rtf", RTF, rtf::read);
}

#[test]
fn damaged_html() {
    feed("html", HTML, html::read);
}

#[test]
fn damaged_markdown() {
    feed("markdown", MARKDOWN, markdown::read);
}

#[test]
fn random_bytes() {
    let mut random = Random(12345);
    for _ in 0..2000 {
        let bytes: Vec<u8> = (0..random.below(300)).map(|_| random.below(256) as u8).collect();
        let framed = [&b"{\\rtf1"[..], &bytes].concat();
        for doc in [text::read(&bytes), html::read(&bytes), markdown::read(&bytes), rtf::read(&framed)].into_iter().flatten() {
            check(&doc);
            every_writer(&doc);
        }
    }
}

#[test]
fn large_repetitions_stay_quick() {
    let cases: [(&str, String, Reader); 9] = [
        ("rtf groups", format!("{{\\rtf1 {}", "{\\b x}".repeat(200_000)), rtf::read),
        ("rtf cells", format!("{{\\rtf1\\trowd{}\\intbl{}\\row}}", "\\cellx1".repeat(100_000), "a\\cell".repeat(100_000)), rtf::read),
        ("rtf fonts", format!("{{\\rtf1{{\\fonttbl{}}}x}}", "{\\f1 a;}".repeat(200_000)), rtf::read),
        ("html paragraphs", "<p>x</p>".repeat(50_000), html::read),
        ("html links", format!("<p>{}", "<a href=u>x</a> y ".repeat(5_000)), html::read),
        ("html rows", format!("<table>{}</table>", "<tr><td rowspan=2>a</td></tr>".repeat(5_000)), html::read),
        ("markdown quotes", ">".repeat(100_000), markdown::read),
        ("markdown lists", (0..3_000).map(|i| format!("{}- a\n", "  ".repeat(i))).collect(), markdown::read),
        ("markdown stars", "**a ".repeat(100_000), markdown::read),
    ];
    for (name, input, read) in cases {
        let start = Instant::now();
        let result = read(input.as_bytes());
        if let Ok(doc) = &result {
            check(doc);
        }
        eprintln!("{name}: {} KiB, {:?}, {}", input.len() / 1024, start.elapsed(), if result.is_ok() { "read" } else { "refused" });
        assert!(start.elapsed() < Duration::from_secs(20), "{name}");
    }
}
