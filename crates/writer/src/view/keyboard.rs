//! Keys: global shortcuts, and typing or moving in the document.

use super::Canvas;
use crate::action::Action;
use crate::autocorrect;
use crate::session::Session;
use eframe::egui::{self, Event, ImeEvent, Key, Modifiers};
use rt_document::{Alignment, Range, Story, StyleId};
use rt_editor::{Command, ListKind, Motion};
use rt_layout::Move;

fn shortcut(key: Key, m: Modifiers, in_text: bool) -> Option<Action> {
    let shift = m.shift;
    Some(match key {
        Key::F1 => Action::Shortcuts,
        Key::F10 if m.command => Action::ToggleMarks,
        _ if !m.command => return None,
        Key::N => Action::New,
        Key::O => Action::Open,
        Key::S if shift => Action::SaveAs,
        Key::S => Action::Save,
        Key::P => Action::ExportPdf,
        Key::W => Action::Close,
        Key::Q => Action::Quit,
        Key::F if !m.alt => Action::Find,
        Key::H => Action::Find,
        Key::Num0 if !m.alt => Action::ZoomTo(1.0),
        Key::Plus | Key::Equals if !shift && !m.alt => Action::ZoomBy(1.1),
        Key::Minus if !m.alt => Action::ZoomBy(1.0 / 1.1),
        _ if !in_text => return None,
        Key::Z if shift => Action::Redo,
        Key::Z => Action::Undo,
        Key::Y => Action::Redo,
        Key::A => Action::SelectAll,
        Key::B => Action::Bold,
        Key::I => Action::Italic,
        Key::U => Action::Underline,
        Key::E if shift => Action::ToggleTracking,
        Key::X if shift => Action::Strike,
        Key::Period if shift => Action::Superscript,
        Key::Comma if shift => Action::Subscript,
        Key::L => Action::Align(Alignment::Start),
        Key::E => Action::Align(Alignment::Center),
        Key::R => Action::Align(Alignment::End),
        Key::J => Action::Align(Alignment::Justify),
        Key::OpenBracket => Action::Grow(-1.0),
        Key::CloseBracket => Action::Grow(1.0),
        Key::Backslash => Action::ClearFormat,
        Key::M if shift => Action::Indent(false),
        Key::M if m.alt => Action::Comment,
        Key::M => Action::Indent(true),
        Key::K => Action::Link,
        Key::F if m.alt => Command::InsertNote(rt_document::NoteKind::Footnote).into(),
        Key::Num7 if shift => Action::List(ListKind::Numbers),
        Key::Num8 if shift => Action::List(ListKind::Bullets),
        Key::Num1 if m.alt => Action::Style(StyleId::heading(1)),
        Key::Num2 if m.alt => Action::Style(StyleId::heading(2)),
        Key::Num3 if m.alt => Action::Style(StyleId::heading(3)),
        Key::Num0 if m.alt => Action::Style(StyleId::normal()),
        Key::Enter if shift => Command::ColumnBreak.into(),
        Key::Enter => Command::PageBreak.into(),
        _ => return None,
    })
}

fn delete(canvas: &mut Canvas, session: &mut Session, forward: bool, word: bool) {
    if let Some(id) = canvas.object.take() {
        session.run(Command::DeleteDrawing(id));
        return;
    }
    session.run(match (forward, word) {
        (false, false) => Command::Backspace,
        (false, true) => Command::DeleteWordBack,
        (true, false) => Command::Delete,
        (true, true) => Command::DeleteWordForward,
    });
}

/// Up, down, page and line ends follow the lines on screen.
fn line_move(canvas: &mut Canvas, session: &mut Session, to: Move, extend: bool) {
    let head = session.range().head.clone();
    let goal = canvas.goal.filter(|_| !matches!(to, Move::LineStart | Move::LineEnd));
    if let Some((target, goal)) = canvas.layout.as_ref().and_then(|l| l.go(&head, to, goal)) {
        canvas.goal = Some(goal);
        let anchor = if extend { session.range().anchor.clone() } else { target.clone() };
        session.select(Range { anchor, head: target });
    }
}

fn navigate(canvas: &mut Canvas, session: &mut Session, key: Key, m: Modifiers) -> bool {
    let word = m.command || m.alt;
    let line = match key {
        Key::ArrowUp if !m.command => Some(Move::LineUp),
        Key::ArrowDown if !m.command => Some(Move::LineDown),
        Key::PageUp => Some(Move::PageUp),
        Key::PageDown => Some(Move::PageDown),
        Key::Home if !m.command => Some(Move::LineStart),
        Key::End if !m.command => Some(Move::LineEnd),
        _ => None,
    };
    if let Some(line) = line {
        line_move(canvas, session, line, m.shift);
        return true;
    }
    let motion = match key {
        Key::ArrowLeft if word => Motion::PreviousWord,
        Key::ArrowRight if word => Motion::NextWord,
        Key::ArrowLeft => Motion::PreviousCharacter,
        Key::ArrowRight => Motion::NextCharacter,
        Key::ArrowUp => Motion::PreviousParagraph,
        Key::ArrowDown => Motion::NextParagraph,
        Key::Home => Motion::Start,
        Key::End => Motion::End,
        _ => return false,
    };
    canvas.goal = None;
    session.move_to(motion, m.shift);
    true
}

/// Escape lets go of the picture, then of the header or note, then of the selection.
fn escape(canvas: &mut Canvas, session: &mut Session) {
    if canvas.object.take().is_some() {
        return;
    }
    let head = session.range().head.clone();
    if head.story == Story::Body {
        session.caret_at(head);
    } else {
        let start = canvas.layout.as_ref().and_then(|l| l.hit_in(canvas.current_page, Default::default(), |s| s == Story::Body));
        session.caret_at(start.unwrap_or_else(|| rt_document::Position::body(0, 0)));
    }
}

fn key(canvas: &mut Canvas, session: &mut Session, key: Key, m: Modifiers) -> bool {
    if canvas.object.is_none() && navigate(canvas, session, key, m) {
        return true;
    }
    match key {
        Key::Backspace => delete(canvas, session, false, m.command),
        Key::Delete => delete(canvas, session, true, m.command),
        Key::Enter if !m.command => {
            session.run(if m.shift { Command::LineBreak } else { Command::Split });
        }
        Key::Tab => {
            session.run(if m.shift { Command::BackTab } else { Command::Tab });
        }
        Key::Escape => escape(canvas, session),
        _ => return false,
    }
    canvas.goal = None;
    true
}

fn typed(canvas: &mut Canvas, session: &mut Session, text: String, correct: bool) -> bool {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    if text.is_empty() {
        return false;
    }
    canvas.object = None;
    canvas.goal = None;
    let one = text.chars().count() == 1;
    let changed = session.run(Command::Insert(text));
    if changed && one && correct {
        autocorrect::apply(session);
    }
    changed
}

/// Handles this frame's events. `in_text` says whether the document has the keyboard.
pub fn handle(ctx: &egui::Context, canvas: &mut Canvas, session: &mut Session, in_text: bool, correct: bool) -> Vec<Action> {
    let mut actions = Vec::new();
    let (events, modifiers) = ctx.input(|i| (i.events.clone(), i.modifiers));
    let mut moved = false;
    for event in events {
        match event {
            Event::Key { key: k, pressed: true, modifiers: m, .. } => {
                if let Some(action) = shortcut(k, m, in_text) {
                    ctx.input_mut(|i| i.consume_key(m, k));
                    actions.push(action);
                } else if in_text && canvas.preedit.is_empty() {
                    moved |= key(canvas, session, k, m);
                }
            }
            Event::Text(text) if in_text => moved |= typed(canvas, session, text, correct),
            Event::Ime(ImeEvent::Preedit { text, .. }) if in_text => canvas.preedit = text,
            Event::Ime(ImeEvent::Commit(text)) if in_text => {
                canvas.preedit.clear();
                moved |= typed(canvas, session, text, correct);
            }
            Event::Copy if in_text => actions.push(Action::Copy),
            Event::Cut if in_text => actions.push(Action::Cut),
            Event::Paste(pasted) if in_text => {
                actions.push(if modifiers.shift { Action::PastePlain(pasted) } else { Action::Paste(pasted) });
            }
            _ => {}
        }
    }
    if moved {
        canvas.reveal = true;
        canvas.restart_blink(ctx);
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_that_edit_need_the_document() {
        let ctrl = Modifiers::COMMAND;
        assert_eq!(shortcut(Key::B, ctrl, true), Some(Action::Bold));
        assert_eq!(shortcut(Key::B, ctrl, false), None);
        assert_eq!(shortcut(Key::S, ctrl, false), Some(Action::Save));
        assert_eq!(shortcut(Key::B, Modifiers::NONE, true), None);
    }
}
