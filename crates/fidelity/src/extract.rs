//! Reads a PDF back as words with their places and as page pictures, with the Poppler tools.

mod bbox;
mod raster;

pub use bbox::parse_bbox;
pub use raster::{Raster, read_png, write_png};

use crate::tool;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Resolution of the page pictures.
pub const DPI: u32 = 96;
/// Pages drawn at most: a runaway layout must not fill the disk.
pub const MAX_PICTURES: usize = 100;
const MAX_TEXT_PAGES: &str = "500";

/// One word of a page; lengths in points from the top left corner.
#[derive(Clone, PartialEq, Debug)]
pub struct Word {
    pub text: String,
    pub x_min: f64,
    pub y_min: f64,
    pub x_max: f64,
    pub y_max: f64,
    /// Number of the line on its page, as Poppler groups them.
    pub line: usize,
}

/// A PDF read back: the words of each page and the files of the page pictures.
#[derive(Clone, Debug, Default)]
pub struct Rendering {
    pub pages: Vec<Vec<Word>>,
    pub pictures: Vec<PathBuf>,
}

/// Fills `dir` with the words and pictures of `pdf`.
pub fn extract(pdf: &Path, dir: &Path) -> Result<(), String> {
    let timeout = Duration::from_secs(120);
    let log = dir.join("poppler.log");
    let mut text = Command::new("pdftotext");
    text.args(["-bbox-layout", "-l", MAX_TEXT_PAGES]).arg(pdf).arg(dir.join("words.html"));
    tool::run(&mut text, timeout, &log)?;
    let mut draw = Command::new("pdftoppm");
    draw.args(["-png", "-r", &DPI.to_string(), "-l", &MAX_PICTURES.to_string()]).arg(pdf).arg(dir.join("page"));
    tool::run(&mut draw, timeout, &log)
}

/// Reads what [`extract`] left in `dir`.
pub fn load(dir: &Path) -> Result<Rendering, String> {
    let path = dir.join("words.html");
    let html = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let pages = parse_bbox(&html)?;
    let mut pictures: Vec<(u32, PathBuf)> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let number = path.file_name()?.to_str()?.strip_prefix("page-")?.strip_suffix(".png")?.parse().ok()?;
            Some((number, path))
        })
        .collect();
    pictures.sort();
    Ok(Rendering { pages, pictures: pictures.into_iter().map(|(_, p)| p).collect() })
}
