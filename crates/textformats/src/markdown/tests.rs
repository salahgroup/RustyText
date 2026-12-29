#![allow(clippy::panic)] // A test fails by panicking.

use super::*;
use rt_document::{Block, CharProps, Document, Inline, MarkKind, Paragraph};
use std::sync::Arc;

fn parse(source: &str) -> Document {
    match from_str(source) {
        Ok(doc) => doc,
        Err(e) => panic!("{e}"),
    }
}

/// What must survive a round trip, without the identifiers.
fn summary(doc: &Document) -> Vec<String> {
    fn walk(doc: &Document, blocks: &[Arc<Block>], out: &mut Vec<String>) {
        for block in blocks {
            match &**block {
                Block::Paragraph(p) => {
                    let runs: Vec<String> = p
                        .runs_with_ranges()
                        .map(|(r, run)| {
                            let c = doc.char_format(p, run);
                            let flags = [c.bold, c.italic, c.strike, c.font.contains("Mono")].map(u8::from);
                            format!("{:?}{flags:?}", &p.text[r])
                        })
                        .collect();
                    let links: Vec<_> =
                        p.marks.iter().filter_map(|m| matches!(m.kind, MarkKind::Link { .. }).then_some(&m.range)).collect();
                    out.push(format!("{} {:?} {runs:?} {links:?}", p.style.0, p.list.map(|l| l.level)));
                }
                Block::Table(t) => {
                    for row in &t.rows {
                        out.push(format!("row {}", row.header));
                        row.cells.iter().for_each(|c| walk(doc, &c.blocks, out));
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(doc, &doc.sections[0].blocks, &mut out);
    doc.notes.values().for_each(|n| walk(doc, &n.blocks, &mut out));
    out
}

const SAMPLE: &str = "---\ntitle: Essai\nauthor: A\n---\n\n# Titre\n\nUn **gras**, un *italique*, ~~barré~~ et `code`\\\nà la ligne.[^n]\n\n\
- un\n- deux\n  1. sous\n  2. liste\n- [x] fait\n\n> cité\n\n```\nfn main() {}\n\n```\n\n| a | b |\n|:---:|---:|\n| **c** | d |\n\n\
[lien](https://example.org/ \"t\") <br> ![alt](https://example.org/x.png)\n\n---\n\n[^n]: La *note*.\n";

#[test]
fn a_document_round_trips() {
    let first = parse(SAMPLE);
    assert_eq!(first.meta.title, "Essai");
    let written = to_string(&first);
    let second = parse(&written);
    assert_eq!(summary(&first), summary(&second), "{written}");
    assert_eq!(to_string(&second), written);
    for expected in ["# Titre", "- un", "  1. sous", "- [x] fait", "> cité", "| :---: | ---: |", "[^1]: La *note*.", "---"] {
        assert!(written.contains(expected), "{expected} in\n{written}");
    }
}

#[test]
fn awkward_text_stays_text() {
    let lines = [
        "# pas un titre",
        "- pas une liste",
        "12. non plus",
        "> ni ça",
        "a*b*c _d_ e_f",
        "[x](y) <b> &amp; `z` \\n",
        "| a |",
        "===",
        "~~x~~ !",
        "    retrait",
        "fin  ",
        "+ x",
        ":--",
        "<https://x>",
        "![i](j)",
        "[^1]: x",
        "***",
    ];
    for line in lines {
        let doc = Document { ..Document::from_text(line) };
        let written = to_string(&doc);
        assert_eq!(parse(&written).plain_text(), line, "{written:?}");
    }
}

#[test]
fn every_mix_of_formats_survives_next_to_punctuation() {
    let words = ["a", "(b)", " ", "c.", "“d”", "e "];
    let mut seed = 7u64;
    let mut next = |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % n
    };
    for _ in 0..400 {
        let mut p = Paragraph::default();
        p.text.push('z');
        p.runs.push(rt_document::Run { len: 1, style: None, props: CharProps::default() });
        for _ in 0..6 {
            let props = CharProps { bold: (next(2) == 0).then_some(true), italic: (next(3) == 0).then_some(true), ..CharProps::default() };
            crate::build::push_text(&mut p, words[next(words.len() as u64) as usize], None, &props);
        }
        crate::build::push_text(&mut p, "z", None, &CharProps::default());
        let mut doc = Document::new();
        doc.sections[0].blocks = vec![Arc::new(Block::Paragraph(p.clone()))];
        let written = to_string(&doc);
        let back = parse(&written);
        assert_eq!(back.plain_text(), p.text, "{written:?}");
        let flags = |doc: &Document| {
            let Some(q) = doc.sections[0].blocks[0].as_paragraph() else { panic!("no paragraph") };
            q.runs_with_ranges()
                .flat_map(|(r, run)| q.text[r].chars().map(move |c| (c, run.props.bold, run.props.italic)))
                .filter(|c| !c.0.is_whitespace())
                .collect::<Vec<_>>()
        };
        assert_eq!(flags(&back), flags(&doc), "{written:?}");
    }
}

#[test]
fn html_blocks_and_pictures_are_read() {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAYAAAC56t6BAAAADklEQVR4nGNgIAz+AwEAH/AE/G2aX8kAAAAASUVORK5CYII=";
    let doc = parse(&format!("<div><p>dans <b>du</b> HTML</p></div>\n\n![x](data:image/png;base64,{png})\n\n[j](javascript:x)"));
    assert_eq!(doc.plain_text(), "dans du HTML\n\nj");
    assert!(doc.sections[0].blocks.iter().filter_map(|b| b.as_paragraph()).any(|p| matches!(p.inlines[..], [Inline::Drawing(_)])));
    assert!(doc.sections[0].blocks.iter().filter_map(|b| b.as_paragraph()).all(|p| p.marks.is_empty()));
    let written = to_string(&doc);
    assert!(written.contains("![x][image1]") && written.contains("[image1]: data:image/png;base64,"));
    assert_eq!(parse(&written).media.len(), 1);
}
