//! Lays a document out with both engines and compares where the words land.

#![allow(dead_code)] // Each test file uses a part of this.

pub mod fodt;
mod fodt_table;

use rt_core::Length;
use rt_document::Document;
use rt_fonts::FontStore;
use rt_layout::{Engine, Layout};
use rt_scene::Item;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `$SOFFICE`, the LibreOffice to compare with.
fn soffice() -> Option<std::ffi::OsString> {
    std::env::var_os("SOFFICE").filter(|p| Path::new(p).exists())
}

#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    /// Points from the left of the page, and of the baseline from its top.
    pub x: f64,
    pub baseline: f64,
    /// Size of the font: a change of size starts a new word for `pdftotext`.
    pub size: f64,
}

pub type Pages = Vec<Vec<Word>>;

pub fn layout(doc: &Document) -> (Engine, Layout) {
    let mut engine = Engine::new(FontStore::bundled());
    let layout = engine.layout(doc);
    (engine, layout)
}

/// Words of our layout: glyphs of one baseline not separated by a space.
pub fn ours(layout: &Layout) -> Pages {
    fn walk(items: &[Item], out: &mut Vec<(Word, f64)>) {
        for item in items {
            match item {
                Item::Glyphs(run) => {
                    let mut current: Option<(Word, f64)> = None;
                    let baseline = run.origin.y.to_pt();
                    for glyph in run.glyphs.iter() {
                        let from = glyph.cluster as usize;
                        let to = run.glyphs.iter().map(|g| g.cluster as usize).filter(|&c| c > from).min().unwrap_or(run.text.len());
                        let text = run.text.get(from..to).unwrap_or_default();
                        let x = (run.origin.x + glyph.x).to_pt();
                        let end = x + glyph.advance.to_pt();
                        if text.trim().is_empty() {
                            out.extend(current.take());
                        } else if let Some((word, right)) = &mut current {
                            word.text.push_str(text);
                            *right = end;
                        } else {
                            current = Some((Word { text: text.to_owned(), x, baseline, size: run.size.to_pt() }, end));
                        }
                    }
                    out.extend(current);
                }
                Item::Group { items, .. } => walk(items, out),
                _ => {}
            }
        }
    }
    layout
        .pages
        .iter()
        .map(|page| {
            let mut pieces = Vec::new();
            walk(&page.items, &mut pieces);
            // Runs that touch on one baseline are one word.
            let mut words: Vec<(Word, f64)> = Vec::new();
            for (word, right) in pieces {
                match words.last_mut() {
                    Some((last, end))
                        if (last.baseline - word.baseline).abs() < 0.01 && last.size == word.size && (word.x - *end).abs() < 0.3 =>
                    {
                        last.text.push_str(&word.text);
                        *end = right;
                    }
                    _ => words.push((word, right)),
                }
            }
            words.into_iter().map(|w| w.0).collect()
        })
        .collect()
}

fn work_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).expect("work directory");
    dir
}

/// Words of the same document rendered by LibreOffice; `None` when it is not installed.
pub fn theirs(doc: &Document, name: &str, ascent: f64) -> Option<Pages> {
    let Some(soffice) = soffice() else {
        eprintln!("SOFFICE not set: comparison skipped");
        return None;
    };
    let dir = work_dir(name);
    let source = dir.join(format!("{name}.fodt"));
    std::fs::write(&source, fodt::write(doc)).expect("write fodt");
    let _ = std::fs::remove_file(dir.join(format!("{name}.pdf")));
    let profile = format!("-env:UserInstallation=file://{}", dir.join("profile").display());
    let status = Command::new(soffice)
        .args([&profile, "--headless", "--convert-to", "pdf", "--outdir"])
        .arg(&dir)
        .arg(&source)
        .output()
        .expect("run soffice");
    assert!(status.status.success(), "soffice failed");
    let bbox = Command::new("pdftotext").arg("-bbox").arg(dir.join(format!("{name}.pdf"))).arg("-").output().expect("pdftotext");
    Some(parse(&String::from_utf8_lossy(&bbox.stdout), ascent))
}

/// `ascent` is the share of a word box of `pdftotext` above the baseline: ascender over ascender plus descender.
fn parse(xml: &str, ascent: f64) -> Pages {
    let number = |line: &str, key: &str| -> f64 {
        line.split(&format!("{key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|s| s.parse().ok()).unwrap_or(0.0)
    };
    let mut pages: Pages = Vec::new();
    for line in xml.lines() {
        if line.contains("<page ") {
            pages.push(Vec::new());
        }
        let Some(rest) = line.trim().strip_prefix("<word ") else { continue };
        let text = rest.split('>').nth(1).and_then(|s| s.split('<').next()).unwrap_or_default();
        let text = text.replace("&apos;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
        let (top, bottom) = (number(rest, "yMin"), number(rest, "yMax"));
        if let Some(page) = pages.last_mut() {
            page.push(Word { text, x: number(rest, "xMin"), baseline: top + (bottom - top) * ascent, size: 0.0 });
        }
    }
    pages
}

#[derive(Debug, Default)]
pub struct Difference {
    pub pages: (usize, usize),
    pub words: usize,
    /// Words whose text or page differ.
    pub unmatched: usize,
    pub max_dx: f64,
    pub max_dy: f64,
    pub first: Option<String>,
}

pub fn compare(a: &Pages, b: &Pages) -> Difference {
    let mut d = Difference { pages: (a.len(), b.len()), ..Difference::default() };
    for (page, (ours, theirs)) in a.iter().zip(b).enumerate() {
        // Both are sorted the same way: the order of extraction differs between the two.
        let sorted = |words: &[Word]| {
            let mut w = words.to_vec();
            w.sort_by(|p, q| {
                p.text.cmp(&q.text).then((p.baseline / 3.0).round().total_cmp(&(q.baseline / 3.0).round())).then(p.x.total_cmp(&q.x))
            });
            w
        };
        let (ours, theirs) = (sorted(ours), sorted(theirs));
        let mut used = vec![false; theirs.len()];
        for word in &ours {
            d.words += 1;
            let distance = |t: &Word| (t.x - word.x).abs() + (t.baseline - word.baseline).abs();
            let best = theirs
                .iter()
                .enumerate()
                .filter(|(i, t)| !used[*i] && t.text == word.text)
                .min_by(|p, q| distance(p.1).total_cmp(&distance(q.1)));
            match best {
                Some((i, t)) if distance(t) < 8.0 => {
                    used[i] = true;
                    if std::env::var_os("LO_DETAIL").is_some() && distance(t) > 0.6 {
                        println!("p{} {:?} ours {:.2},{:.2} LO {:.2},{:.2}", page + 1, word.text, word.x, word.baseline, t.x, t.baseline);
                    }
                    d.max_dx = d.max_dx.max((t.x - word.x).abs());
                    if (t.baseline - word.baseline).abs() > d.max_dy {
                        d.max_dy = (t.baseline - word.baseline).abs();
                    }
                }
                other => {
                    d.unmatched += 1;
                    d.first.get_or_insert_with(|| format!("page {}: {word:?} vs {:?}", page + 1, other.map(|o| o.1)));
                }
            }
        }
        for (t, used) in theirs.iter().zip(used) {
            if !used {
                d.first.get_or_insert_with(|| format!("page {}: only LibreOffice has {t:?}", page + 1));
            }
        }
    }
    d
}

/// Runs both engines and checks the pages, the words and their places.
pub fn check(doc: &Document, name: &str, ascent: f64, tolerance: f64) -> Option<Difference> {
    let (_, layout) = layout(doc);
    let theirs = theirs(doc, name, ascent)?;
    let ours = ours(&layout);
    // Both sides as text, to read a difference line by line.
    std::fs::write(work_dir(name).join("ours.txt"), rows(&ours)).expect("write rows");
    std::fs::write(work_dir(name).join("theirs.txt"), rows(&theirs)).expect("write rows");
    let d = compare(&ours, &theirs);
    println!("{name}: {d:?}");
    assert_eq!(d.pages.0, d.pages.1, "{name}: page count");
    assert_eq!(d.unmatched, 0, "{name}: {:?}", d.first);
    assert!(d.max_dx <= tolerance && d.max_dy <= tolerance, "{name}: off by {:.2}/{:.2} pt", d.max_dx, d.max_dy);
    Some(d)
}

pub fn pt(v: f64) -> Length {
    Length::pt(v)
}

/// Ascender shares of the bundled families.
pub const SERIF: f64 = 1825.0 / 2268.0;
pub const SANS: f64 = 1854.0 / 2288.0;
pub const CARLITO: f64 = 0.75;

/// One line of text per baseline of each page.
fn rows(pages: &Pages) -> String {
    let mut out = String::new();
    for (n, page) in pages.iter().enumerate() {
        let mut words = page.clone();
        words.sort_by(|a, b| ((a.baseline / 2.0).round()).total_cmp(&(b.baseline / 2.0).round()).then(a.x.total_cmp(&b.x)));
        out.push_str(&format!("== page {}\n", n + 1));
        let mut line = f64::MIN;
        for word in words {
            if (word.baseline - line).abs() > 1.0 {
                line = word.baseline;
                out.push_str(&format!("\n{:6.1} {:6.1} ", word.baseline, word.x));
            }
            out.push_str(&word.text);
            out.push(' ');
        }
        out.push('\n');
    }
    out
}
