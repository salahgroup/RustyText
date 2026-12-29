//! `compare`: the text line by line and the pages pixel by pixel, both as RustyText sees them.

use crate::args::Compare;
use crate::failure::{DIFFERENT, Failure, SUCCESS};
use crate::info::print;
use crate::office::{Office, Pages, guard, read_file};
use rt_document::Document;
use rt_fidelity::compare::ink_count;
use rt_fidelity::extract::Raster;
use similar::TextDiff;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

const SCALE: f64 = 96.0 / 72.0;
/// Pages drawn and lines of differences shown at most.
const MAX_PAGES: usize = 500;
const MAX_LINES: usize = 200;

pub fn compare(options: &Compare, office: &dyn Office, out: &mut dyn Write) -> Result<u8, Failure> {
    let open = |path: &Path| {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        guard(|| office.open(&read_file(path)?, &name)).map(|(d, _)| d).map_err(|e| Failure::input(path, e))
    };
    let (first, second) = (open(&options.first)?, open(&options.second)?);
    let text_differs = text(&first, &second, out)?;
    let pages_differ = pages(office, (&options.first, &first), (&options.second, &second), out)?;
    Ok(if text_differs || pages_differ { DIFFERENT } else { SUCCESS })
}

fn text(first: &Document, second: &Document, out: &mut dyn Write) -> Result<bool, Failure> {
    let (a, b) = (first.plain_text() + "\n", second.plain_text() + "\n");
    if a == b {
        print(out, "text: identical\n")?;
        return Ok(false);
    }
    let diff = TextDiff::configure().timeout(Duration::from_secs(10)).diff_lines(&a, &b);
    let unified = diff.unified_diff().context_radius(1).to_string();
    let mut shown: String = unified.lines().take(MAX_LINES).map(|l| format!("{l}\n")).collect();
    if unified.lines().count() > MAX_LINES {
        shown.push_str("…\n");
    }
    print(out, &format!("text: differs\n{shown}"))?;
    Ok(true)
}

fn pages(office: &dyn Office, first: (&Path, &Document), second: (&Path, &Document), out: &mut dyn Write) -> Result<bool, Failure> {
    let lay_out = |(path, document)| -> Result<_, Failure> {
        let path: &Path = path;
        let pages = guard(|| office.lay_out(document, &path.to_string_lossy())).map_err(|e| Failure::output(path, e))?;
        Ok((path, pages))
    };
    let (mut a, mut b) = (lay_out(first)?, lay_out(second)?);
    let (count_a, count_b) = (a.1.count(), b.1.count());
    print(out, &format!("pages: {count_a} / {count_b}\n"))?;
    let mut differs = count_a != count_b;
    for page in 0..count_a.max(count_b).min(MAX_PAGES) {
        let draw = |(path, pages): &mut (&Path, Box<dyn Pages + '_>)| -> Result<Raster, Failure> {
            if page >= pages.count() {
                return Ok(Raster::default());
            }
            guard(|| pages.draw(page, SCALE)).map_err(|e| Failure::output(path, e))
        };
        let (left, right) = (draw(&mut a)?, draw(&mut b)?);
        if left != right {
            differs = true;
            let alike = ink_count(&left, &right).score().unwrap_or(1.0) * 100.0;
            // Rounded down: pages that differ are never announced as fully alike.
            let alike = (alike * 10.0).floor().min(999.0) / 10.0;
            print(out, &format!("page {}: {alike:.1} % alike\n", page + 1))?;
        }
    }
    Ok(differs)
}
