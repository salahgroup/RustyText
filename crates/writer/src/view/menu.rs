//! The menu of the right button: what can be done with what is under the pointer.

use super::{Canvas, Sheet, link_at, objects, zones};
use crate::action::Action;
use crate::i18n::Lang;
use crate::session::Session;
use crate::spelling::Word;
use crate::widgets;
use eframe::egui::{self, Pos2, Response};
use lucide_icons::Icon;
use rt_core::NodeId;
use rt_document::{MarkKind, Range};
use rt_editor::Command;
use rt_layout::Layout;

/// What was under the pointer when the menu opened.
#[derive(Default)]
pub(super) struct Context {
    /// A misspelled word, its suggestions.
    misspelled: Option<(Word, Vec<String>)>,
    /// Synonyms of the word under the pointer.
    synonyms: Vec<String>,
    word: Option<Range>,
    link: Option<String>,
    object: Option<NodeId>,
    comment: bool,
    revision: bool,
}

impl Canvas {
    pub(super) fn open_context(&mut self, session: &mut Session, layout: &Layout, sheet: &Sheet, at: Pos2) {
        let mut context = Context { object: objects::drawing_at(session, layout, sheet, at), ..Context::default() };
        if let Some(id) = context.object {
            self.object = Some(id);
            objects::select_host(session, id);
            self.context = context;
            return;
        }
        self.object = None;
        let story = session.range().head.story;
        let Some((page, point)) = sheet.locate(at) else { return };
        let Some(position) = layout.hit_in(page, point, zones::accepts(story)) else { return };
        let (a, b) = session.range().ordered();
        let inside = !session.range().is_caret()
            && a.compare(&position) != Some(std::cmp::Ordering::Greater)
            && b.compare(&position) != Some(std::cmp::Ordering::Less);
        // A click outside the selection moves the caret there first.
        if !inside {
            session.caret_at(position.clone());
        }
        if let Some(word) = self.spelling.word_at(session, &position) {
            context.word = Some(word.range.clone());
            if word.wrong {
                let suggestions = self.spelling.suggest(&word);
                context.misspelled = Some((word, suggestions));
            } else if session.range().is_caret() {
                context.synonyms = rt_language::synonyms(&word.text, &word.language).into_iter().take(10).collect();
            }
        }
        context.link = link_at(session, &position);
        if let Some(p) = session.doc().paragraph(&position) {
            let here = |m: &&rt_document::Mark| m.range.start <= position.offset && position.offset <= m.range.end;
            context.comment = p.marks.iter().filter(here).any(|m| matches!(m.kind, MarkKind::Comment(_)));
            context.revision = p.marks.iter().filter(here).any(|m| matches!(m.kind, MarkKind::Revision(_)));
        }
        self.context = context;
    }

    pub(super) fn context_menu(&mut self, response: &Response, session: &Session, lang: Lang) -> Vec<Action> {
        let mut out = Vec::new();
        let context = &self.context;
        let in_table = session.range().head.path.len() > 1;
        egui::Popup::context_menu(response).show(|ui| {
            ui.set_width(280.0);
            egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 60.0).show(ui, |ui| {
                items(ui, context, lang, in_table, &mut out);
            });
        });
        out
    }
}

type Entry<'a> = (Icon, &'a str, &'a str, Action);

fn group(ui: &mut egui::Ui, entries: Vec<Entry<'_>>, out: &mut Vec<Action>) {
    for (icon, label, keys, action) in entries {
        if widgets::menu_item(ui, Some(icon), label, keys, false).clicked() {
            out.push(action);
        }
    }
}

fn language(ui: &mut egui::Ui, context: &Context, lang: Lang, out: &mut Vec<Action>) {
    if let Some((word, suggestions)) = &context.misspelled {
        if suggestions.is_empty() {
            widgets::caption(ui, lang.pick("Aucune suggestion", "No suggestion"));
        }
        for suggestion in suggestions.iter().take(7) {
            if widgets::menu_item(ui, None, suggestion, "", false).clicked() {
                out.push(Action::ReplaceWord(word.range.clone(), suggestion.clone()));
            }
        }
        let entries = vec![
            (
                Icon::Plus,
                lang.pick("Ajouter au dictionnaire", "Add to dictionary"),
                "",
                Action::LearnWord(word.text.clone(), word.language.clone()),
            ),
            (Icon::EyeOff, lang.pick("Ignorer", "Ignore"), "", Action::IgnoreWord(word.text.clone(), word.language.clone())),
        ];
        group(ui, entries, out);
        ui.separator();
    }
    if let Some(range) = context.word.as_ref().filter(|_| !context.synonyms.is_empty()) {
        ui.menu_button(lang.pick("Synonymes", "Synonyms"), |ui| {
            for synonym in &context.synonyms {
                if widgets::menu_item(ui, None, synonym, "", false).clicked() {
                    out.push(Action::ReplaceWord(range.clone(), synonym.clone()));
                }
            }
        });
        ui.separator();
    }
}

fn items(ui: &mut egui::Ui, context: &Context, lang: Lang, in_table: bool, out: &mut Vec<Action>) {
    language(ui, context, lang, out);
    group(
        ui,
        vec![
            (Icon::Scissors, lang.pick("Couper", "Cut"), "Ctrl+X", Action::Cut),
            (Icon::Copy, lang.pick("Copier", "Copy"), "Ctrl+C", Action::Copy),
            (Icon::ClipboardPaste, lang.pick("Coller", "Paste"), "Ctrl+V", Action::PasteRequest),
        ],
        out,
    );
    if let Some(id) = context.object {
        ui.separator();
        group(
            ui,
            vec![(
                Icon::Trash2,
                lang.pick("Supprimer l’objet", "Delete object"),
                "",
                Action::Command(Box::new(Command::DeleteDrawing(id))),
            )],
            out,
        );
        return;
    }
    if in_table {
        ui.separator();
        ui.menu_button(lang.pick("Modifier le tableau", "Edit table"), |ui| table_items(ui, lang, out));
    }
    ui.separator();
    let mut others = vec![(Icon::MessageSquarePlus, lang.pick("Commenter", "Comment"), "Ctrl+Alt+M", Action::Comment)];
    if let Some(url) = &context.link {
        others.push((Icon::ExternalLink, lang.pick("Ouvrir le lien", "Open link"), "", Action::OpenLink(url.clone())));
        others.push((Icon::Unlink, lang.pick("Retirer le lien", "Remove link"), "", Action::Command(Box::new(Command::RemoveLink))));
    } else {
        others.push((Icon::Link, lang.pick("Lien…", "Link…"), "Ctrl+K", Action::Link));
    }
    if context.revision {
        let command = |c| Action::Command(Box::new(c));
        others.push((
            Icon::Check,
            lang.pick("Accepter la modification", "Accept change"),
            "",
            command(Command::AcceptChanges { all: false }),
        ));
        others.push((Icon::X, lang.pick("Refuser la modification", "Reject change"), "", command(Command::RejectChanges { all: false })));
    }
    if context.comment {
        others.push((Icon::MessageSquare, lang.pick("Voir le commentaire", "Show comment"), "", Action::ShowComments));
    }
    group(ui, others, out);
}

fn table_items(ui: &mut egui::Ui, lang: Lang, out: &mut Vec<Action>) {
    let e = |icon, fr: &'static str, en: &'static str, command: Command| (icon, lang.pick(fr, en), "", Action::from(command));
    ui.set_width(290.0);
    group(
        ui,
        vec![
            e(Icon::ArrowUpToLine, "Insérer une ligne au-dessus", "Insert row above", Command::InsertRow { below: false }),
            e(Icon::ArrowDownToLine, "Insérer une ligne en dessous", "Insert row below", Command::InsertRow { below: true }),
            e(Icon::ArrowLeftToLine, "Insérer une colonne à gauche", "Insert column left", Command::InsertColumn { after: false }),
            e(Icon::ArrowRightToLine, "Insérer une colonne à droite", "Insert column right", Command::InsertColumn { after: true }),
            e(Icon::Rows3, "Supprimer les lignes", "Delete rows", Command::DeleteRows),
            e(Icon::Columns3, "Supprimer les colonnes", "Delete columns", Command::DeleteColumns),
            e(Icon::Trash2, "Supprimer le tableau", "Delete table", Command::DeleteTable),
            e(Icon::TableCellsMerge, "Fusionner les cellules", "Merge cells", Command::MergeCells),
            e(Icon::TableCellsSplit, "Scinder la cellule", "Split cell", Command::SplitCell { rows: 1, columns: 2 }),
        ],
        out,
    );
}
