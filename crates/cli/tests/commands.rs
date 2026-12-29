//! The commands, run over a small stand-in office: a document is the lines of a text file, a form feed ends a page.

use clap::Parser;
use rt_cli::args::Options;
use rt_cli::office::{Office, Pages};
use rt_core::{Error, Length, Result, Size};
use rt_document::Document;
use rt_fidelity::extract::{Raster, read_png};
use rt_files::Format;
use std::fs;
use std::path::{Path, PathBuf};

struct Fake;

struct FakePages(Vec<String>);

impl Office for Fake {
    fn open(&self, bytes: &[u8], _name: &str) -> Result<(Document, Format)> {
        let text = std::str::from_utf8(bytes).map_err(|e| Error::invalid("text", e))?;
        Ok((Document::from_text(text), Format::Text))
    }

    fn save(&self, document: &Document, format: Format) -> Result<Vec<u8>> {
        Ok(format!("{format:?}:{}", document.plain_text()).into_bytes())
    }

    fn lay_out<'a>(&self, document: &'a Document, _name: &str) -> Result<Box<dyn Pages + 'a>> {
        Ok(Box::new(FakePages(document.plain_text().split('\u{c}').map(str::to_owned).collect())))
    }
}

impl Pages for FakePages {
    fn count(&self) -> usize {
        self.0.len()
    }

    fn size(&self, _page: usize) -> Option<Size> {
        Some(Size::new(Length::pt(30.0), Length::pt(10.0)))
    }

    fn pdf(&self) -> Result<Vec<u8>> {
        Ok(format!("%PDF {}", self.0.len()).into_bytes())
    }

    /// One black pixel per character of the page.
    fn draw(&mut self, page: usize, _scale: f64) -> Result<Raster> {
        let mut raster = Raster::filled(64, 4, [255; 3]);
        let length = self.0.get(page).map_or(0, String::len);
        (0..length).for_each(|x| raster.set(x * 3, 1, [0; 3]));
        Ok(raster)
    }
}

/// Empty folder of its own for each test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rt-cli-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    assert!(fs::create_dir_all(&dir).is_ok());
    dir
}

fn file(dir: &Path, name: &str, content: &str) -> String {
    let path = dir.join(name);
    assert!(fs::write(&path, content).is_ok());
    path.to_string_lossy().into_owned()
}

/// Exit code, standard output and error output.
fn cli(arguments: &[&str]) -> (u8, String, String) {
    let Ok(options) = Options::try_parse_from(std::iter::once(&"rustytext-cli").chain(arguments)) else {
        return (2, String::new(), String::new());
    };
    let (mut out, mut errors) = (Vec::new(), Vec::new());
    let code = rt_cli::run(&options, &Fake, &mut out, &mut errors);
    (code, String::from_utf8_lossy(&out).into_owned(), String::from_utf8_lossy(&errors).into_owned())
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn every_format_is_converted_beside_the_input() {
    let dir = folder("formats");
    let input = file(&dir, "a.in", "bonjour");
    let expected = [("docx", "Docx:"), ("odt", "Odt:"), ("html", "Html:"), ("md", "Markdown:"), ("txt", "Text:")];
    for (to, start) in expected {
        assert_eq!(cli(&["convert", &input, "--to", to]).0, 0, "{to}");
        assert_eq!(read(&dir.join(format!("a.{to}"))), format!("{start}bonjour"));
    }
    assert_eq!(cli(&["convert", &input, "--to", "pdf", "-o", &format!("{}/b.out", dir.display())]).0, 0);
    assert_eq!(read(&dir.join("b.out")), "%PDF 1");
}

#[test]
fn several_inputs_go_into_a_folder_and_a_bad_one_does_not_stop_the_others() {
    let dir = folder("batch");
    let (a, b) = (file(&dir, "a.in", "un"), file(&dir, "b.in", "deux"));
    let missing = dir.join("missing.in").to_string_lossy().into_owned();
    let out = dir.join("out").to_string_lossy().into_owned();
    let (code, _, errors) = cli(&["convert", &a, &missing, &b, "--to", "txt", "-o", &out]);
    assert_eq!(code, 3);
    assert!(errors.contains("missing.in"), "{errors}");
    assert_eq!((read(&dir.join("out/a.txt")), read(&dir.join("out/b.txt"))), ("Text:un".into(), "Text:deux".into()));
    assert_eq!(fs::read_dir(dir.join("out")).map(Iterator::count).unwrap_or(0), 2, "no temporary file left");
}

#[test]
fn inputs_are_never_replaced_and_outputs_never_shared() {
    let dir = folder("safety");
    let input = file(&dir, "a.txt", "précieux");
    let (code, _, errors) = cli(&["convert", &input, "--to", "txt"]);
    assert!(code == 4 && errors.contains("input file"), "{errors}");
    assert_eq!(read(Path::new(&input)), "précieux");
    let other = file(&dir, "a.in", "autre");
    let (code, _, errors) = cli(&["convert", &input, &other, "--to", "pdf"]);
    assert!(code == 4 && errors.contains("another input"), "{errors}");
    assert_eq!(cli(&["convert", &input, &other, "--to", "pdf", "-o", &input]).0, 2);
}

#[test]
fn each_page_gives_a_picture() {
    let dir = folder("pictures");
    let input = file(&dir, "a.in", "ab\u{c}cde");
    assert_eq!(cli(&["convert", &input, "--to", "png"]).0, 0);
    let ink = |name: &str| read_png(&dir.join(name)).map(|r| r.pixels.iter().filter(|p| **p == [0; 3]).count());
    assert_eq!((ink("a-1.png"), ink("a-2.png")), (Ok(2), Ok(3)));
    assert_eq!(cli(&["convert", &input, "--to", "png", "--dpi", "100000"]).0, 2);
}

#[test]
fn info_and_text_describe_documents() {
    let dir = folder("info");
    let (a, b) = (file(&dir, "a.in", "un deux\ntrois"), file(&dir, "b.in", "x"));
    let (code, out, _) = cli(&["info", &a]);
    assert!(code == 0 && out.contains("pages: 1") && out.contains("words: 3") && out.contains("paragraphs: 2"), "{out}");
    let (_, json, _) = cli(&["info", "--json", &a, &b]);
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    assert_eq!((parsed[0]["words"].as_u64(), parsed[1]["characters"].as_u64()), (Some(3), Some(1)));
    assert_eq!(cli(&["text", &a]).1, "un deux\ntrois\n");
    assert!(cli(&["text", &a, &b]).1.contains("==> "));
}

#[test]
fn compare_tells_same_from_different() {
    let dir = folder("compare");
    let (a, same) = (file(&dir, "a.in", "un\ndeux"), file(&dir, "same.in", "un\ndeux"));
    let other = file(&dir, "other.in", "un\ntrois\u{c}fin");
    let (code, out, _) = cli(&["compare", &a, &same]);
    assert_eq!((code, out.as_str()), (0, "text: identical\npages: 1 / 1\n"));
    let (code, out, _) = cli(&["compare", &a, &other]);
    assert!(code == 1 && out.contains("-deux") && out.contains("+trois") && out.contains("pages: 1 / 2"), "{out}");
    assert!(out.contains("page 2: 0.0 % alike"), "{out}");
}

#[test]
fn the_real_program_gives_clear_codes() {
    let dir = folder("binary");
    let damaged = file(&dir, "damaged.odt", "PK\u{3}\u{4} a cut archive");
    let run = |arguments: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_rustytext-cli")).args(arguments).output();
        output.map(|o| (o.status.code(), String::from_utf8_lossy(&o.stderr).into_owned())).unwrap_or_default()
    };
    assert_eq!(run(&["--help"]).0, Some(0));
    assert_eq!(run(&["convert", &damaged]).0, Some(2));
    let (code, errors) = run(&["text", &damaged, "/nonexistent.docx"]);
    assert_eq!(code, Some(3));
    assert!(errors.contains("damaged.odt") && errors.contains("nonexistent.docx"), "{errors}");
}
