#![allow(clippy::panic)]
mod common;

use common::*;
use rt_core::{Length, NodeId, Size};
use rt_document::{
    Anchor, Drawing, DrawingKind, Field, FieldKind, HeaderVariant, Inline, MarkKind, Media, NoteKind, Position, Range, Story,
};
use rt_editor::Command as C;

fn png(byte: u8) -> Box<Media> {
    Box::new(Media { mime: "image/png".into(), bytes: vec![byte; 4] })
}

fn image(e: &mut rt_editor::Editor, byte: u8) {
    run(e, C::InsertImage { media: png(byte), width: Length::cm(2.0), height: Length::cm(1.0) });
}

fn marks(e: &rt_editor::Editor, block: usize) -> Vec<(std::ops::Range<usize>, MarkKind)> {
    paragraph(e, block).marks.iter().map(|m| (m.range.clone(), m.kind.clone())).collect()
}

#[test]
fn pictures_share_their_bytes_and_can_change() {
    let mut e = editor("ab");
    image(&mut e, 1);
    image(&mut e, 1);
    image(&mut e, 2);
    assert_eq!((e.document.media.len(), paragraph(&e, 0).inlines.len()), (2, 3));
    let Inline::Drawing(d) = &paragraph(&e, 0).inlines[0] else { panic!("not a drawing") };
    let mut bigger = d.clone();
    bigger.size = Size::new(Length::cm(5.0), Length::cm(5.0));
    let id = bigger.id;
    run(&mut e, C::ChangeDrawing(bigger.clone()));
    let Inline::Drawing(d) = &paragraph(&e, 0).inlines[0] else { panic!("not a drawing") };
    assert_eq!(d.size.width, Length::cm(5.0));
    // A change that would break the document is refused.
    let mut broken = bigger;
    broken.kind = DrawingKind::Image { media: rt_document::MediaId("absent".into()), crop: Default::default(), opacity: 1.0 };
    assert!(!run(&mut e, C::ChangeDrawing(broken)));
    run(&mut e, C::DeleteDrawing(id));
    assert_eq!(paragraph(&e, 0).inlines.len(), 2);
}

#[test]
fn text_is_edited_inside_a_frame() {
    let mut e = editor("corps");
    let frame = Drawing {
        id: NodeId::new(),
        kind: DrawingKind::TextFrame {
            blocks: rt_document::Document::from_text("cadre").sections[0].blocks.clone(),
            padding: Default::default(),
            fill: None,
        },
        size: Size::new(Length::cm(4.0), Length::cm(2.0)),
        anchor: Anchor::Inline,
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: String::new(),
        description: String::new(),
    };
    run(&mut e, C::InsertDrawing(Box::new(frame)));
    let Inline::Drawing(d) = &paragraph(&e, 0).inlines[0] else { panic!("no frame") };
    let story = Story::Frame(d.id);
    e.select(Range::caret(Position { story, ..Position::body(0, 5) }));
    assert_eq!(e.story(), story);
    run(&mut e, C::Insert("!".into()));
    run(&mut e, C::Split);
    run(&mut e, C::Insert("ligne".into()));
    let found = e.find_all(&rt_editor::Query { pattern: "cadre!".into(), ..Default::default() }).expect("query");
    assert_eq!(found[0].anchor.story, story);
    run(&mut e, C::InsertTable { rows: 1, columns: 1 });
    undo_all(&mut e);
    assert_eq!(text(&e), "corps");
}

#[test]
fn notes_live_as_long_as_their_reference() {
    let mut e = editor("texte");
    caret(&mut e, 0, 5);
    run(&mut e, C::InsertNote(NoteKind::Footnote));
    let id = *e.document.notes.keys().next().expect("a note");
    assert_eq!(e.story(), Story::Note(id));
    run(&mut e, C::Insert("Au bas.".into()));
    assert_eq!(e.document.notes[&id].blocks[0].as_paragraph().map(|p| p.text.as_str()), Some("Au bas."));
    // Copying the reference copies the note.
    let all = paragraph(&e, 0).text.len();
    select(&mut e, (0, 0), (0, all));
    let copied = e.copy().expect("selection");
    let end = paragraph(&e, 0).text.len();
    caret(&mut e, 0, end);
    run(&mut e, C::Paste(Box::new(copied)));
    assert_eq!(e.document.notes.len(), 2);
    select(&mut e, (0, 0), (0, end));
    run(&mut e, C::Delete);
    assert_eq!(e.document.notes.len(), 1);
    undo_all(&mut e);
    assert!(e.document.notes.is_empty());
}

#[test]
fn comments_replies_and_resolution() {
    let mut e = editor("à relire ici");
    e.author = "Ada Lovelace".into();
    select(&mut e, (0, 0), (0, 9));
    run(&mut e, C::InsertComment("Vraiment ?".into()));
    let id = *e.document.comments.keys().next().expect("a comment");
    assert_eq!(e.document.comments[&id].initials, "AL");
    run(&mut e, C::ReplyComment { to: id, text: "Oui".into() });
    run(&mut e, C::ResolveComment { id, resolved: true });
    assert!(e.document.comments[&id].resolved);
    assert_eq!(e.document.comments.len(), 2);
    run(&mut e, C::DeleteComment(id));
    assert!(e.document.comments.is_empty() && marks(&e, 0).is_empty());
    e.undo();
    // Deleting the commented text takes the thread with it.
    select(&mut e, (0, 0), (0, 9));
    run(&mut e, C::Delete);
    assert!(e.document.comments.is_empty());
}

#[test]
fn links_bookmarks_and_fields() {
    let mut e = editor("voir ");
    caret(&mut e, 0, 5);
    run(&mut e, C::InsertLink { url: "https://example.org".into(), title: String::new(), text: "le site".into() });
    assert_eq!(text(&e), "voir le site");
    caret(&mut e, 0, 7);
    assert_eq!(e.state().link.as_deref(), Some("https://example.org"));
    // Typing after a link is plain again.
    caret(&mut e, 0, 12);
    run(&mut e, C::Insert(".".into()));
    assert_eq!(paragraph(&e, 0).runs.last().and_then(|r| r.style.clone()), None);
    caret(&mut e, 0, 7);
    run(&mut e, C::RemoveLink);
    assert!(marks(&e, 0).is_empty() && paragraph(&e, 0).runs.len() == 1);
    select(&mut e, (0, 0), (0, 4));
    run(&mut e, C::InsertBookmark("ici".into()));
    select(&mut e, (0, 5), (0, 7));
    run(&mut e, C::InsertBookmark("ici".into()));
    assert_eq!(marks(&e, 0), [(5..7, MarkKind::Bookmark { name: "ici".into() })]);
    run(&mut e, C::DeleteBookmark("ici".into()));
    assert!(marks(&e, 0).is_empty());
    caret(&mut e, 0, 0);
    run(&mut e, C::InsertField(Field { kind: FieldKind::PageCount, result: "3".into() }));
    assert!(text(&e).starts_with('3'));
}

#[test]
fn headers_are_created_edited_and_removed() {
    let mut e = editor("corps");
    let edit = |variant, footer| C::EditHeader { section: 0, footer, variant };
    run(&mut e, edit(HeaderVariant::Default, false));
    run(&mut e, C::Insert("En-tête".into()));
    assert_eq!(e.story(), Story::Header { section: 0, variant: HeaderVariant::Default });
    run(&mut e, edit(HeaderVariant::First, true));
    assert!(e.document.sections[0].page.first_page_differs);
    run(&mut e, edit(HeaderVariant::Even, false));
    assert!(e.document.settings.even_odd_headers);
    run(&mut e, C::RemoveHeader { section: 0, footer: false, variant: HeaderVariant::Even });
    assert_eq!(e.story(), Story::Body);
    assert!(e.document.sections[0].page.header.even.is_none());
    assert!(!run(&mut e, C::EditHeader { section: 7, footer: false, variant: HeaderVariant::Default }));
    undo_all(&mut e);
    assert!(e.document.sections[0].page.header.default.is_none());
}

#[test]
fn a_table_of_contents_follows_the_headings() {
    let mut e = editor("\nUn\ncorps\nDeux\nTrois");
    for (block, level) in [(1, 1), (3, 2), (4, 3)] {
        caret(&mut e, block, 0);
        run(&mut e, C::Style(rt_document::StyleId::heading(level)));
    }
    caret(&mut e, 0, 0);
    run(&mut e, C::InsertToc { levels: 2 });
    assert_eq!(paragraph(&e, 0).style.0, "TOC1");
    assert_eq!((paragraph(&e, 0).plain_text(), paragraph(&e, 1).plain_text()), ("Un\t".to_owned(), "Deux\t".to_owned()));
    assert_eq!(e.document.sections[0].blocks.len(), 7);
    caret(&mut e, 3, 2);
    run(&mut e, C::Insert(" bis".into()));
    run(&mut e, C::UpdateToc);
    assert_eq!(paragraph(&e, 0).plain_text(), "Un bis\t");
    assert_eq!(e.document.sections[0].blocks.len(), 7);
    undo_all(&mut e);
    assert_eq!(e.document.sections[0].blocks.len(), 5);
}
