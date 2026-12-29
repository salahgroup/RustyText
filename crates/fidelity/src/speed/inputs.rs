//! The documents measured: written as flat OpenDocument, then saved by LibreOffice in each input format.

use crate::extract::{Raster, write_png};
use base64::Engine as _;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const FORMATS: [&str; 4] = ["docx", "odt", "rtf", "html"];
/// Name and number of pages aimed at; the real number is counted on the PDF.
pub const DOCUMENTS: [(&str, usize); 7] =
    [("empty", 0), ("letter", 1), ("p50", 50), ("p400", 400), ("p1500", 1500), ("images", 40), ("tables", 60)];
/// Files of the batch.
pub const BATCH: usize = 200;

const HEAD: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.text">
<office:styles>
<style:default-style style:family="paragraph"><style:text-properties style:font-name="Liberation Serif" fo:font-family="'Liberation Serif'" fo:font-size="11pt" fo:language="en" fo:country="GB"/></style:default-style>
<style:style style:name="Standard" style:family="paragraph"><style:paragraph-properties fo:margin-bottom="0.2cm" fo:orphans="2" fo:widows="2"/></style:style>
<style:style style:name="Heading_20_1" style:display-name="Heading 1" style:family="paragraph" style:parent-style-name="Standard" style:default-outline-level="1"><style:paragraph-properties fo:margin-top="0.5cm" fo:keep-with-next="always"/><style:text-properties fo:font-size="16pt" fo:font-weight="bold"/></style:style>
</office:styles>
<office:automatic-styles>
<style:style style:name="B" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
<style:style style:name="I" style:family="text"><style:text-properties fo:font-style="italic" fo:color="#1f4e79"/></style:style>
<style:style style:name="J" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:text-align="justify"/></style:style>
<style:style style:name="C" style:family="table-cell"><style:table-cell-properties fo:border="0.5pt solid #000000" fo:padding="0.1cm"/></style:style>
</office:automatic-styles>
<office:body><office:text>
"##;
const TAIL: &str = "</office:text></office:body></office:document>\n";

const WORDS: &str = "the report shows that every section of this document was written to measure how quickly an office suite reads \
    lays out and saves long texts with headings lists tables and pictures on many pages without any special treatment";

/// `count` words, different from one `seed` to the next.
fn words(seed: usize, count: usize) -> String {
    let all: Vec<&str> = WORDS.split_whitespace().collect();
    (0..count).filter_map(|i| all.get((seed * 7 + i * 3 + i * i % 11) % all.len()).copied()).collect::<Vec<_>>().join(" ")
}

fn paragraph(body: &mut String, n: usize) {
    if n % 8 == 0 {
        let _ = writeln!(body, r#"<text:h text:style-name="Heading_20_1" text:outline-level="1">Chapter {}</text:h>"#, n / 8 + 1);
    }
    let _ = writeln!(
        body,
        r#"<text:p text:style-name="{}">{} <text:span text:style-name="B">{}</text:span> {} <text:span text:style-name="I">{}</text:span> {}.</text:p>"#,
        if n % 2 == 0 { "J" } else { "Standard" },
        words(n, 20),
        words(n + 1, 3),
        words(n + 2, 30),
        words(n + 3, 4),
        words(n + 4, 25)
    );
}

fn table(body: &mut String, n: usize, rows: usize) {
    let _ = writeln!(body, r#"<table:table table:name="T{n}"><table:table-column table:number-columns-repeated="5"/>"#);
    for row in 0..rows {
        body.push_str("<table:table-row>");
        for cell in 0..5 {
            let _ = write!(
                body,
                r#"<table:table-cell table:style-name="C"><text:p>{}</text:p></table:table-cell>"#,
                words(n + row * 5 + cell, 4)
            );
        }
        body.push_str("</table:table-row>\n");
    }
    body.push_str("</table:table>\n<text:p/>\n");
}

/// A photograph-like picture: smooth colours with some noise, so that it does not compress to nothing.
fn picture(n: usize, scratch: &Path) -> Result<String, String> {
    let (width, height) = (800, 500);
    let pixel = |i: usize| {
        let (x, y) = (i % width, i / width);
        let noise = (i.wrapping_mul(2_654_435_761) >> 13) % 17;
        [((x + n * 37) % 256) as u8, ((y + n * 91) % 256) as u8, ((x + y) / 6 + noise) as u8]
    };
    let raster = Raster { width, height, pixels: (0..width * height).map(pixel).collect() };
    write_png(scratch, &raster)?;
    let bytes = fs::read(scratch).map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Body of the document `name`, about `pages` long.
fn body(name: &str, pages: usize, scratch: &Path) -> Result<String, String> {
    let mut body = String::new();
    match name {
        "empty" => body.push_str("<text:p/>\n"),
        "letter" => {
            for n in 1..5 {
                paragraph(&mut body, n);
            }
        }
        "images" => {
            for n in 0..pages * 2 {
                let data = picture(n, scratch)?;
                let _ = writeln!(
                    body,
                    r#"<text:p><draw:frame draw:name="P{n}" text:anchor-type="as-char" svg:width="15cm" svg:height="9.4cm"><draw:image draw:mime-type="image/png"><office:binary-data>{data}</office:binary-data></draw:image></draw:frame></text:p>"#
                );
                paragraph(&mut body, n * 8 + 1);
            }
        }
        "tables" => {
            for n in 0..pages * 2 {
                table(&mut body, n, 10);
            }
        }
        // Nine such paragraphs fill a page, headings and a table now and then included.
        _ => {
            for n in 0..pages * 9 {
                paragraph(&mut body, n);
                if n % 40 == 39 {
                    table(&mut body, n, 4);
                }
            }
        }
    }
    Ok(body)
}

/// The LibreOffice filter that writes a format.
pub fn export_filter(format: &str) -> &'static str {
    match format {
        "pdf" => "writer_pdf_Export",
        "docx" => "MS Word 2007 XML",
        "odt" => "writer8",
        "rtf" => "Rich Text Format",
        "html" => "HTML (StarWriter)",
        _ => "Text (encoded)",
    }
}

/// HTML opens in the web editor, which cannot save as a text document, unless the text filter is asked for.
pub fn import_filter(input: &Path) -> Option<&'static str> {
    input.extension().is_some_and(|e| e == "html").then_some("HTML (StarWriter)")
}

/// `soffice --convert-to` of `inputs` into `folder`.
pub fn convert_command(soffice: &Path, profile: &Path, inputs: &[PathBuf], format: &str, folder: &Path) -> Command {
    let mut command = Command::new(soffice);
    command.arg(format!("-env:UserInstallation=file://{}", profile.display())).arg("--headless");
    if let Some(filter) = inputs.first().and_then(|i| import_filter(i)) {
        command.arg(format!("--infilter={filter}"));
    }
    let options = if format == "txt" { ":UTF8" } else { "" };
    command.arg("--convert-to").arg(format!("{format}:{}{options}", export_filter(format))).arg("--outdir").arg(folder).args(inputs);
    command
}

/// The file of document `name` in `format`, made on the first use and kept.
pub fn prepare(soffice: &Path, work: &Path, name: &str, pages: usize, format: &str) -> Result<PathBuf, String> {
    let folder = work.join("inputs");
    let path = folder.join(format!("{name}.{format}"));
    if path.is_file() {
        return Ok(path);
    }
    fs::create_dir_all(&folder).map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
    let source = folder.join(format!("{name}.fodt"));
    if !source.is_file() {
        let text = body(name, pages, &folder.join("picture.png"))?;
        fs::write(&source, format!("{HEAD}{text}{TAIL}")).map_err(|e| e.to_string())?;
    }
    let mut command = convert_command(soffice, &work.join("profile"), &[source], format, &folder);
    crate::tool::run(&mut command, Duration::from_secs(900), &folder.join("soffice.log"))?;
    if path.is_file() { Ok(path) } else { Err(format!("LibreOffice did not write {}", path.display())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_grow_with_their_pages() {
        let scratch = std::env::temp_dir().join(format!("rt-speed-{}.png", std::process::id()));
        let size = |name, pages| body(name, pages, &scratch).map(|b| b.len()).unwrap_or(0);
        assert!(size("p50", 50) > 10 * size("letter", 1) && size("tables", 2) > 1000 && size("images", 1) > 40_000);
        assert_ne!(words(1, 5), words(2, 5));
        let _ = fs::remove_file(scratch);
    }
}
