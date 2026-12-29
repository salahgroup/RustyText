//! What is read from a file LibreOffice wrote, feature by feature.

use rt_document::*;

fn rich() -> Document {
    rt_odf::read(include_bytes!("data/rich.odt")).unwrap_or_default()
}

fn paragraphs(doc: &Document) -> Vec<&Paragraph> {
    doc.sections.iter().flat_map(|s| &s.blocks).filter_map(|b| b.as_paragraph()).collect()
}

fn paragraph<'a>(doc: &'a Document, start: &str) -> &'a Paragraph {
    let found = paragraphs(doc).into_iter().find(|p| p.plain_text().starts_with(start));
    assert!(found.is_some(), "no paragraph starts with {start:?}");
    found.unwrap_or_else(|| Box::leak(Box::default()))
}

fn inlines(doc: &Document) -> Vec<&Inline> {
    paragraphs(doc).into_iter().flat_map(|p| &p.inlines).collect()
}

fn marks(doc: &Document) -> Vec<(&str, &MarkKind)> {
    paragraphs(doc).into_iter().flat_map(|p| p.marks.iter().map(|m| (p.text.get(m.range.clone()).unwrap_or_default(), &m.kind))).collect()
}

#[test]
fn metadata_and_styles() {
    let doc = rich();
    assert_eq!((doc.meta.title.as_str(), doc.meta.author.as_str(), doc.meta.keywords.len()), ("Rich test", "Ann", 2));
    assert_eq!(doc.meta.custom.get("Project").map(String::as_str), Some("Odf"));
    assert_eq!(doc.settings.language.0, "en-GB");
    let heading = paragraphs(&doc).into_iter().find(|p| p.plain_text() == "First part").unwrap_or_else(|| paragraph(&doc, "First part"));
    assert_eq!(heading.style, StyleId::heading(1));
    assert_eq!(doc.para_format(heading).outline_level, 1);
    assert_eq!(doc.char_format(heading, &heading.runs[0]).size.to_pt(), 18.0);
    let indented = paragraph(&doc, "Indented");
    let format = doc.para_format(indented);
    assert_eq!((format.alignment, format.tabs.len(), format.tabs[0].leader), (Alignment::Justify, 1, TabLeader::Dots));
    assert!(indented.plain_text().contains("and    spaces,\ttab,\nsecond line"), "{:?}", indented.plain_text());
    let bold = indented.runs_with_ranges().find(|(r, _)| &indented.text[r.clone()] == "bold italic red").map(|(_, r)| r);
    let bold = bold.map(|run| doc.char_format(indented, run));
    assert!(bold.is_some_and(|f| f.bold && f.italic && f.color == Some(rt_core::Color::rgb(255, 0, 0))));
}

#[test]
fn lists_nest_and_go_on() {
    let doc = rich();
    let list = |start| doc.list_of(paragraph(&doc, start)).map(|l| (l.list, l.level, l.restart));
    let numbered = list("one").map(|l| l.0);
    assert_eq!(list("one a").map(|l| (Some(l.0), l.1)), Some((numbered, 1)));
    assert_eq!(list("three"), numbered.map(|id| (id, 0, None)), "the second list goes on");
    assert_eq!(list("continuation of two"), None);
    let bullet = list("bullet").and_then(|l| doc.lists.get(&l.0)).map(|d| d.levels[0].marker.clone());
    assert_eq!(bullet, Some(Marker::Bullet("•".into())));
}

#[test]
fn tables_with_merges() {
    let doc = rich();
    let table = doc.sections.iter().flat_map(|s| &s.blocks).find_map(|b| b.as_table());
    let Some(table) = table else { return assert!(table.is_some()) };
    assert_eq!((table.grid.len(), table.rows.len(), table.rows[0].header), (3, 3, true));
    assert_eq!(table.rows[1].cells.iter().map(|c| (c.span, c.merge)).collect::<Vec<_>>(), [(2, CellMerge::None), (1, CellMerge::Start)]);
    assert_eq!(table.rows[2].cells[2].merge, CellMerge::Continue);
}

#[test]
fn notes_comments_fields_links_and_bookmarks() {
    let doc = rich();
    assert_eq!(doc.notes.values().map(|n| n.kind).collect::<Vec<_>>(), [NoteKind::Footnote, NoteKind::Endnote]);
    let comment = doc.comments.values().next().map(|c| c.author.as_str());
    assert_eq!(comment, Some("Ann"));
    let marks = marks(&doc);
    assert!(marks.iter().any(|(text, k)| *text == "commented range" && matches!(k, MarkKind::Comment(_))));
    assert!(marks.iter().any(|(text, k)| *text == "a link" && matches!(k, MarkKind::Link { url, .. } if url == "https://example.org/")));
    assert!(marks.iter().any(|(text, k)| *text == "bookmarked part" && matches!(k, MarkKind::Bookmark { name } if name == "mark1")));
    // A range over two paragraphs is one mark in each.
    let two: Vec<&str> = marks.iter().filter(|(_, k)| matches!(k, MarkKind::Bookmark { name } if name == "two")).map(|m| m.0).collect();
    assert_eq!(two, ["starts here", "and ends"]);
    let kinds: Vec<&FieldKind> =
        inlines(&doc).into_iter().filter_map(|i| if let Inline::Field(f) = i { Some(&f.kind) } else { None }).collect();
    assert!(kinds.contains(&&FieldKind::PageCount) && kinds.contains(&&FieldKind::Author));
    assert!(kinds.iter().any(|k| matches!(k, FieldKind::Date { format, fixed: false } if format == "dd/MM/yyyy")), "{kinds:?}");
    assert!(kinds.iter().any(|k| matches!(k, FieldKind::Reference { bookmark, page: false } if bookmark == "mark1")));
    assert!(kinds.iter().any(|k| matches!(k, FieldKind::Sequence { name, .. } if name == "Figure")));
}

#[test]
fn pictures_frames_and_shapes() {
    let doc = rich();
    let drawings: Vec<&Drawing> =
        inlines(&doc).into_iter().filter_map(|i| if let Inline::Drawing(d) = i { Some(&**d) } else { None }).collect();
    assert!(drawings.iter().any(|d| matches!(d.kind, DrawingKind::Image { .. }) && d.anchor == Anchor::Inline));
    assert!(
        drawings
            .iter()
            .any(|d| matches!(d.kind, DrawingKind::Image { .. }) && matches!(d.anchor, Anchor::Floating { wrap: Wrap::Square, .. }))
    );
    assert!(drawings.iter().any(|d| matches!(d.kind, DrawingKind::TextFrame { .. })));
    assert!(drawings.iter().any(|d| matches!(&d.kind, DrawingKind::Shape(s) if s.kind == ShapeKind::Ellipse)));
    assert!(drawings.iter().any(|d| matches!(&d.kind, DrawingKind::Shape(s) if s.kind == ShapeKind::Line)));
    assert!(doc.media.values().any(|m| m.mime == "image/png"));
    // The star has no place in the model and is kept whole; the formula is shown by its picture, its object kept.
    let kept: Vec<&String> = inlines(&doc)
        .into_iter()
        .filter_map(|i| if let Inline::Unknown { format, xml, .. } = i { format.starts_with("odf").then_some(xml) } else { None })
        .collect();
    assert!(kept.iter().any(|x| x.contains("star5")) && kept.iter().any(|x| x.contains("draw:object")));
    assert!(doc.media.keys().any(|k| k.0.ends_with("content.xml")), "the formula itself is kept");
}

#[test]
fn pages_sections_and_headers() {
    let doc = rich();
    let columns: Vec<u8> = doc.sections.iter().map(|s| s.page.columns.count).collect();
    assert_eq!(columns, [1, 2, 1, 1], "{:?}", doc.sections.iter().map(|s| s.start).collect::<Vec<_>>());
    assert_eq!(doc.sections[1].start, SectionStart::Continuous);
    let wide = &doc.sections[3].page;
    assert_eq!(wide.orientation(), Orientation::Landscape);
    let text = |blocks: &Option<Vec<std::sync::Arc<Block>>>| {
        blocks.iter().flatten().filter_map(|b| b.as_paragraph()).map(Paragraph::plain_text).collect::<String>()
    };
    assert_eq!(text(&doc.sections[0].page.header.default), "Header of the document");
    assert_eq!(text(&wide.header.default), "Wide header");
    assert_eq!(wide.footer.default, Some(Vec::new()), "a page without footer says so");
    assert!(paragraphs(&doc).iter().any(|p| p.props.page_break_before == Some(true)));
}

#[test]
fn tracked_changes_keep_the_deleted_text() {
    let doc = rich();
    let changed: Vec<(&str, &RevisionKind, &str)> = marks(&doc)
        .into_iter()
        .filter_map(|(text, k)| if let MarkKind::Revision(r) = k { Some((text, &r.kind, r.author.as_str())) } else { None })
        .collect();
    assert!(changed.contains(&("removed words ", &RevisionKind::Deletion, "Bob")));
    assert!(changed.contains(&("inserted words", &RevisionKind::Insertion, "Bob")));
    let all = doc.plain_text();
    assert!(all.contains("First, end of one.\nWhole paragraph.\nStart of the other."), "{all}");
}

#[test]
fn the_table_of_contents_keeps_its_text() {
    let doc = rich();
    assert!(doc.plain_text().contains("Contents\nFirst part\t1"));
    let written = rt_odf::write_flat(&doc).unwrap_or_default();
    let written = String::from_utf8_lossy(&written);
    assert!(written.contains("<text:table-of-content ") && written.contains("<text:index-body>"));
    assert!(written.contains("text:name=\"Named\""), "named sections come back");
}
