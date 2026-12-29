//! Generate fixtures with tests/corpus.py, then run cargo test -p rt-doc --test corpus -- --ignored --nocapture.
use rt_core::{Color, Length};
use rt_document::*;

fn check(key: &str, doc: &Document) -> bool {
    let s = &doc.sections[0];
    let page = &s.page;
    let para = |i: usize| s.blocks.get(i).and_then(|b| b.as_paragraph());
    let Some(p) = para(0) else {
        let Some(t) = s.blocks[0].as_table() else { return false };
        if t.rows.len() != 2 || t.grid.len() != 2 {
            return false;
        }
        let a = &t.rows[0].cells[0];
        return a.borders.top.and_then(|b| b.color) == Color::from_hex("ff0000")
            && a.shading.and_then(|b| b.fill) == Color::from_hex("eeeeee")
            && match key {
                "horizontal" => a.span == 2 && t.rows[0].cells.len() == 1,
                "vertical" => a.merge == CellMerge::Start && t.rows[1].cells[0].merge == CellMerge::Continue,
                "grid" => t.rows.iter().all(|r| r.cells.len() == 2),
                _ => false,
            };
    };
    let f = doc.para_format(p);
    let c = p.runs.get(1).map(|r| doc.char_format(p, r)).unwrap_or_else(|| doc.mark_format(p));
    match key {
        "bold" => c.bold,
        "italic" => c.italic,
        "color" => c.color == Color::from_hex("236789"),
        "underline" => c.underline.style == UnderlineStyle::Single,
        "strike" => c.strike,
        "size" => c.size == Length::pt(19.),
        "highlight" => c.highlight == Color::from_hex("ffff00"),
        "font" => c.font == "Liberation Mono",
        "super" => c.position == VerticalPosition::Superscript,
        "center" => f.alignment == Alignment::Center,
        "fill" => f.shading.fill == Color::from_hex("abcdee"),
        "indent" => (f.indent_start.to_cm() - 1.).abs() < 0.01,
        "tabs" => f.tabs.iter().any(|t| t.align == TabAlign::End && (t.position.to_cm() - 3.).abs() < 0.01),
        "border" => f.borders.top.and_then(|b| b.color) == Color::from_hex("0000ff"),
        "spacing" => f.space_after == Length::pt(12.),
        "numbers" | "bullets" | "roman" => {
            let Some(l) = doc.list_of(p) else { return false };
            if para(1).and_then(|v| doc.list_of(v)) != Some(l) {
                return false;
            }
            let Some(level) = doc.lists.get(&l.list).and_then(|d| d.levels.get(l.level as usize)) else { return false };
            match &level.marker {
                Marker::Bullet(text) => key == "bullets" && text == "•",
                Marker::Number { template, format } => {
                    level.start == 1
                        && ((key == "numbers" && template == "%1." && *format == NumberFormat::Decimal)
                            || (key == "roman" && template == "%1)" && *format == NumberFormat::UpperRoman))
                }
                _ => false,
            }
        }
        "columns" => page.columns.count == 2 && (page.columns.gap.to_cm() - 1.).abs() < 0.01,
        "headers" => {
            page.header.default.as_ref().and_then(|h| h.first()?.as_paragraph()).is_some_and(|p| p.text == "Haut")
                && page.footer.default.as_ref().and_then(|h| h.first()?.as_paragraph()).is_some_and(|p| p.text == "Bas")
        }
        "field" => matches!(p.inlines.first(), Some(Inline::Field(Field { kind: FieldKind::PageNumber { .. }, .. }))),
        "link" => p.marks.iter().any(|m| {
            matches!(&m.kind,MarkKind::Link{url,..} if url=="https://example.org/") && p.text.get(m.range.clone()) == Some("site")
        }),
        "bookmark" => p
            .marks
            .iter()
            .any(|m| matches!(&m.kind,MarkKind::Bookmark{name} if name=="Test") && p.text.get(m.range.clone()) == Some("cible")),
        "comment" => {
            doc.comments.values().any(|c| c.author == "Alice" && c.blocks[0].as_paragraph().is_some_and(|p| p.text == "Avis"))
                && p.marks.iter().any(|m| m.range == (1..2))
        }
        "revision" => p
            .marks
            .iter()
            .any(|m| matches!(&m.kind,MarkKind::Revision(r) if r.kind==RevisionKind::Insertion && r.author=="Alice") && m.range == (1..2)),
        "floating" => {
            matches!(p.inlines.first(),Some(Inline::Drawing(d)) if matches!(d.anchor,Anchor::Floating{..}) && (d.size.width.to_cm()-2.).abs()<0.02)
                && doc.media.values().any(|m| m.mime == "image/png")
        }
        "sections" => doc.sections.len() == 2 && doc.sections[1].start == SectionStart::Continuous,
        "wmf" | "emf" => doc.media.values().any(|m| match m.mime.as_str() {
            "image/emf" if key == "emf" => m.bytes == include_bytes!("rect.emf"),
            "image/wmf" if key == "wmf" => m.bytes == include_bytes!("rect.wmf")[22..],
            _ => false,
        }),
        "png" | "jpeg" => {
            doc.media
                .values()
                .any(|m| m.mime == format!("image/{key}") && m.bytes.starts_with(if key == "png" { b"\x89PNG" } else { b"\xff\xd8" }))
                && matches!(p.inlines.first(), Some(Inline::Drawing(_)))
        }
        "footnote" | "endnote" => {
            doc.notes.values().any(|n| {
                n.blocks[0].as_paragraph().is_some_and(|p| p.text == "Note") && (n.kind == NoteKind::Footnote) == (key == "footnote")
            }) && matches!(p.inlines.first(), Some(Inline::Note(_)))
        }
        "empty" | "unicode" | "breaks" => true,
        _ => false,
    }
}

#[test]
#[ignore = "requires Writer fixtures"]
fn compare() -> std::io::Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/doc-corpus");
    let mut failed = 0;
    let mut count = 0;
    let protected = std::fs::read(path.join("../protected.doc"))?;
    assert!(matches!(rt_doc::read(&protected), Err(rt_core::Error::PasswordRequired)));
    for entry in path.read_dir()? {
        let file = entry?.path();
        if !file.extension().is_some_and(|e| e == "doc") {
            continue;
        }
        count += 1;
        let key = file.file_stem().and_then(|x| x.to_str()).unwrap_or_default();
        let doc = match rt_doc::read(&std::fs::read(&file)?) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("{key} error {e}");
                failed += 1;
                continue;
            }
        };
        let source = std::fs::read_to_string(file.with_extension("source"))?;
        let parts: Vec<_> = source.split('\0').collect();
        let mut lines = vec![];
        let mut styles = vec![];
        let mut levels = vec![];
        let mut tables = vec![];
        for block in doc.sections.iter().flat_map(|s| &s.blocks) {
            match &**block {
                Block::Paragraph(p) => {
                    let mut line = p.plain_text();
                    if let Some(Inline::Note(id)) = p.inlines.first()
                        && let Some(n) = doc.notes.get(id)
                    {
                        let settings = if n.kind == NoteKind::Footnote { &doc.settings.footnotes } else { &doc.settings.endnotes };
                        line = p.text.replace(OBJECT, &settings.format.write(settings.start));
                    }
                    lines.push(line);
                    if p.style == StyleId::normal() {
                        styles.push("Standard")
                    } else if let Some(style) = doc.styles.styles.get(&p.style) {
                        styles.push(&style.name)
                    }
                    for r in &p.runs {
                        if let Some(style) = r.style.as_ref().and_then(|id| doc.styles.styles.get(id))
                            && style.name == "Accent"
                        {
                            styles.push(&style.name)
                        }
                    }
                    if let Some(l) = doc.list_of(p) {
                        levels.push(l.level.to_string())
                    }
                }
                Block::Table(t) => {
                    let mut cells = 0;
                    for c in t.rows.iter().flat_map(|r| &r.cells).filter(|c| c.merge != CellMerge::Continue) {
                        cells += 1;
                        lines.extend(c.blocks.iter().filter_map(|b| b.as_paragraph()).map(Paragraph::plain_text));
                    }
                    tables.push(format!("{}/{cells}", t.rows.len()));
                }
            }
        }
        let text = lines.join("\n");
        let raw = doc.plain_text() == parts[0];
        let named = styles.join(",") == parts[1];
        let lists = levels.join(",") == parts[2];
        let grid = tables.join(",") == parts[3];
        let feature = check(key, &doc);
        let meta = doc.meta.title == "Projet" && doc.meta.author == "Alice" && doc.meta.subject == "Essai";
        let size = doc.sections[0].page.size;
        let page = (size.width.to_cm() - 24.).abs() < 0.01 && (size.height.to_cm() - 18.).abs() < 0.01;
        eprintln!("{key} {text:?} raw={raw} feature={feature} meta={meta} page={page} style={named} lists={lists} tables={grid}");
        if text != parts[0] || !feature || !meta || !page || !named || !lists || !grid {
            failed += 1
        }
    }
    assert_eq!(count, 39);
    assert_eq!(failed, 0);
    Ok(())
}
