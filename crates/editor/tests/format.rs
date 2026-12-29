mod common;

use common::*;
use rt_core::Length;
use rt_document::{Alignment, CharProps, ParaProps, Style, StyleKind, TabAlign, TabLeader, TabStop};
use rt_editor::{Case, Command as C, ListKind};

fn bold() -> CharProps {
    CharProps { bold: Some(true), ..CharProps::default() }
}

#[test]
fn state_reports_what_is_common() {
    let mut e = editor("un deux\ntrois");
    select(&mut e, (0, 0), (0, 2));
    run(&mut e, C::Format(bold()));
    assert_eq!(e.state().char.bold, Some(true));
    select(&mut e, (0, 0), (1, 2));
    let state = e.state();
    assert_eq!((state.char.bold, state.char.font.as_deref(), state.style.map(|s| s.0)), (None, Some("Carlito"), Some("Normal".into())));
    assert!(state.has_selection && state.can_undo && !state.can_redo && !state.in_table);
    run(&mut e, C::Paragraph(ParaProps { alignment: Some(Alignment::Center), ..ParaProps::default() }));
    assert_eq!(e.state().para.alignment, Some(Alignment::Center));
    assert_eq!(paragraph(&e, 1).props.alignment, Some(Alignment::Center));
}

#[test]
fn tab_stops_add_up() {
    let mut e = editor("a");
    let stop = |cm| TabStop { position: Length::cm(cm), align: TabAlign::Start, leader: TabLeader::None };
    for cm in [4.0, 2.0] {
        run(&mut e, C::Paragraph(ParaProps { tabs: Some(vec![stop(cm)]), ..ParaProps::default() }));
    }
    assert_eq!(paragraph(&e, 0).props.tabs, Some(vec![stop(2.0), stop(4.0)]));
}

#[test]
fn styles_are_defined_changed_and_updated_from_the_selection() {
    let mut e = editor("un\ndeux");
    let style = Style { char: bold(), ..Style::new("Mine", StyleKind::Paragraph) };
    run(&mut e, C::DefineStyle { id: "Mine".into(), style: Box::new(style) });
    select(&mut e, (0, 0), (1, 0));
    run(&mut e, C::Style("Mine".into()));
    assert_eq!(e.state().char.bold, Some(true));
    assert!(!run(&mut e, C::Style("Nothing".into())));
    select(&mut e, (0, 0), (0, 2));
    let italic = CharProps { italic: Some(true), ..CharProps::default() };
    run(&mut e, C::Format(italic));
    run(&mut e, C::UpdateStyle("Mine".into()));
    assert_eq!(e.document.styles.styles[&"Mine".into()].char.italic, Some(true));
    assert_eq!(paragraph(&e, 0).runs[0].props, CharProps::default());
    // Every paragraph of the style follows.
    let other = paragraph(&e, 1);
    assert!(e.document.char_format(other, &other.runs[0]).italic);
    // A loop of inheritance is cut.
    let looped = Style { based_on: Some("Mine".into()), ..Style::new("Mine", StyleKind::Paragraph) };
    run(&mut e, C::DefineStyle { id: "Mine".into(), style: Box::new(looped) });
    assert_eq!(e.document.styles.styles[&"Mine".into()].based_on, None);
}

#[test]
fn character_style_clear_and_format_painter() {
    let mut e = editor("source cible");
    select(&mut e, (0, 0), (0, 6));
    run(&mut e, C::Style("Strong".into()));
    run(&mut e, C::Format(CharProps { size: Some(Length::pt(20.0)), ..CharProps::default() }));
    assert_eq!(e.state().char_style.map(|s| s.0), Some("Strong".into()));
    let clip = e.format_clip().expect("a paragraph");
    caret(&mut e, 0, 9);
    run(&mut e, C::ApplyFormat(Box::new(clip)));
    let p = paragraph(&e, 0);
    assert_eq!(p.runs.len(), 3);
    assert_eq!((p.runs[2].style.as_ref().map(|s| s.0.as_str()), p.runs[2].props.size), (Some("Strong"), Some(Length::pt(20.0))));
    select(&mut e, (0, 0), (0, 12));
    run(&mut e, C::ClearFormatting);
    assert_eq!(paragraph(&e, 0).runs.len(), 1);
    assert_eq!(paragraph(&e, 0).runs[0].style, None);
}

#[test]
fn case_changes_keep_runs_and_selection() {
    let mut e = editor("straße. éTÉ ici");
    select(&mut e, (0, 0), (0, 7));
    run(&mut e, C::Format(bold()));
    let end = paragraph(&e, 0).text.len();
    select(&mut e, (0, 0), (0, end));
    run(&mut e, C::ChangeCase(Case::Upper));
    assert_eq!(text(&e), "STRASSE. ÉTÉ ICI");
    assert_eq!(paragraph(&e, 0).runs[0].len, "STRASSE".len());
    assert_eq!(e.selection.ordered().1.offset, paragraph(&e, 0).text.len());
    run(&mut e, C::ChangeCase(Case::Title));
    assert_eq!(text(&e), "Strasse. Été Ici");
    run(&mut e, C::ChangeCase(Case::Sentence));
    assert_eq!(text(&e), "Strasse. Été ici");
    run(&mut e, C::ChangeCase(Case::Toggle));
    assert_eq!(text(&e), "sTRASSE. éTÉ ICI");
    caret(&mut e, 0, 2);
    run(&mut e, C::ChangeCase(Case::Lower));
    assert_eq!(text(&e), "strasse. éTÉ ICI");
}

#[test]
fn lists_with_levels_restart_and_continuation() {
    let mut e = editor("a\nb\nc\nd");
    select(&mut e, (0, 0), (1, 1));
    run(&mut e, C::ToggleList(ListKind::Numbers));
    assert_eq!(e.state().list, Some(ListKind::Numbers));
    let first = paragraph(&e, 0).list.expect("listed").list;
    caret(&mut e, 1, 0);
    run(&mut e, C::Tab);
    assert_eq!(paragraph(&e, 1).list.map(|l| l.level), Some(1));
    run(&mut e, C::BackTab);
    assert_eq!(paragraph(&e, 1).list.map(|l| l.level), Some(0));
    run(&mut e, C::RestartList(Some(5)));
    assert_eq!(paragraph(&e, 1).list.and_then(|l| l.restart), Some(5));
    // A list below, after plain text, then joined to the first.
    caret(&mut e, 3, 0);
    run(&mut e, C::ToggleList(ListKind::Numbers));
    assert_ne!(paragraph(&e, 3).list.map(|l| l.list), Some(first));
    run(&mut e, C::ContinueList);
    assert_eq!(paragraph(&e, 3).list.map(|l| l.list), Some(first));
    // Right below a list, the same list goes on.
    caret(&mut e, 2, 0);
    run(&mut e, C::ToggleList(ListKind::Numbers));
    assert_eq!(paragraph(&e, 2).list.map(|l| l.list), Some(first));
    run(&mut e, C::ToggleList(ListKind::Numbers));
    assert_eq!(paragraph(&e, 2).list, None);
    run(&mut e, C::ToggleList(ListKind::Bullets));
    assert_eq!(e.state().list, Some(ListKind::Bullets));
    undo_all(&mut e);
    assert!(e.document.lists.is_empty());
}

#[test]
fn enter_and_backspace_leave_a_list() {
    let mut e = editor("a");
    run(&mut e, C::ToggleList(ListKind::Bullets));
    caret(&mut e, 0, 1);
    run(&mut e, C::Split);
    run(&mut e, C::ListLevel(1));
    run(&mut e, C::Split);
    assert_eq!(paragraph(&e, 1).list.map(|l| l.level), Some(0));
    run(&mut e, C::Split);
    assert_eq!((paragraph(&e, 1).list, e.document.sections[0].blocks.len()), (None, 2));
    caret(&mut e, 0, 0);
    run(&mut e, C::Backspace);
    assert_eq!((paragraph(&e, 0).list, text(&e).as_str()), (None, "a\n"));
}
