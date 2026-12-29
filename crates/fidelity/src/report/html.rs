use super::Summary;
use crate::compare::difference;
use crate::extract::{Raster, read_png, write_png};
use crate::run::{Measured, parallel};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

/// Pages shown per document.
const SHOWN: usize = 12;

const STYLE: &str = "body{font:14px sans-serif;margin:24px}table{border-collapse:collapse;margin-bottom:24px}\
td,th{border:1px solid #bbb;padding:3px 8px;text-align:right}td:first-child{text-align:left}\
img{width:100%;border:1px solid #999}.pages{display:grid;grid-template-columns:1fr 1fr 1fr;gap:8px;max-width:1500px}\
.error{color:#b00}summary{cursor:pointer;margin:8px 0}";

/// Writes `index.html` in `dir`, documents from worst to best, with the pictures beside it.
pub fn write_html(dir: &Path, summary: &Summary, measured: &[Measured]) -> Result<(), String> {
    let images = dir.join("img");
    if images.exists() {
        fs::remove_dir_all(&images).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&images).map_err(|e| format!("cannot create {}: {e}", images.display()))?;
    let mut worst: Vec<&Measured> = measured.iter().collect();
    worst.sort_by(|a, b| a.score.score.total_cmp(&b.score.score).then_with(|| a.entry.name.cmp(&b.entry.name)));
    let mut out = format!("<!DOCTYPE html><meta charset=\"utf-8\"><title>Fidelity</title><style>{STYLE}</style>");
    let _ = write!(out, "<h1>{} ({}): {:.2} / 100</h1>", escape(&summary.engine), escape(&summary.mode), summary.mean);
    out.push_str("<h2>Topics</h2><table><tr><th>Topic</th><th>Note</th></tr>");
    let mut topics: Vec<_> = summary.topics.iter().collect();
    topics.sort_by(|a, b| a.1.total_cmp(b.1));
    for (topic, note) in topics {
        let _ = write!(out, "<tr><td>{}</td><td>{note:.2}</td></tr>", escape(topic));
    }
    out.push_str("</table><h2>Documents, worst first</h2>");
    table(&mut out, &worst);
    let sections = parallel(worst.iter().enumerate().collect(), |(number, m)| section(dir, number, m))?;
    out.extend(sections);
    fs::write(dir.join("index.html"), out).map_err(|e| format!("cannot write the report: {e}"))
}

fn table(out: &mut String, worst: &[&Measured]) {
    out.push_str("<table><tr><th>Document</th><th>Note</th><th>Pages</th><th>Text</th><th>Lines</th><th>Places</th><th>Picture</th></tr>");
    let share = |v: Option<f64>| v.map_or("–".into(), |v| format!("{:.1} %", v * 100.0));
    for (number, m) in worst.iter().enumerate() {
        let s = &m.score;
        let _ = write!(out, "<tr><td><a href=\"#d{number}\">{}</a></td><td>{:.2}</td>", escape(&m.entry.name), s.score);
        let _ = write!(out, "<td>{} / {}</td>", s.pages[1], s.pages[0]);
        for value in [s.text, s.lines, s.position, s.image] {
            let _ = write!(out, "<td>{}</td>", share(value));
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
}

/// Reference, candidate and difference of each page.
fn section(dir: &Path, number: usize, m: &Measured) -> Result<String, String> {
    let mut out = String::new();
    let _ = write!(out, "<details id=\"d{number}\"><summary>{} — {:.2}</summary>", escape(&m.entry.name), m.score.score);
    if let Some(error) = &m.score.error {
        let _ = write!(out, "<p class=\"error\">{}</p>", escape(error));
    }
    out.push_str("<div class=\"pages\"><b>LibreOffice</b><b>Candidate</b><b>Difference</b>");
    let count = m.reference.pictures.len().max(m.candidate.pictures.len()).min(SHOWN);
    for page in 0..count {
        let copy = |from: Option<&PathBuf>, side: &str| -> Result<(String, Raster), String> {
            let Some(from) = from else { return Ok(("<span>no page</span>".into(), Raster::default())) };
            let name = format!("img/{number}-{page}-{side}.png");
            fs::copy(from, dir.join(&name)).map_err(|e| e.to_string())?;
            Ok((picture(&name), read_png(from)?))
        };
        let (reference, a) = copy(m.reference.pictures.get(page), "ref")?;
        let (candidate, b) = copy(m.candidate.pictures.get(page), "new")?;
        let name = format!("img/{number}-{page}-diff.png");
        write_png(&dir.join(&name), &difference(&a, &b))?;
        let _ = write!(out, "{reference}{candidate}{}", picture(&name));
    }
    out.push_str("</div></details>");
    Ok(out)
}

fn picture(name: &str) -> String {
    format!("<a href=\"{name}\"><img loading=\"lazy\" src=\"{name}\" alt=\"{name}\"></a>")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
