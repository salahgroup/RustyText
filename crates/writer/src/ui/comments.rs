//! The threads of comments in the side panel.

use super::sidebar::Change;
use crate::i18n::Lang;
use crate::theme::{self, palette};
use crate::widgets::{self, icon_button};
use eframe::egui::{self, FontId, RichText, TextEdit, Ui};
use lucide_icons::Icon;
use rt_document::{Comment, CommentId, Document};
use rt_editor::Command;

fn message(ui: &mut Ui, comment: &Comment) {
    let p = palette(ui.ctx());
    ui.label(RichText::new(&comment.author).font(FontId::new(14.0, theme::bold())));
    let body = RichText::new(crate::text::blocks_text(&comment.blocks));
    ui.add(egui::Label::new(if comment.resolved { body.strikethrough().color(p.muted) } else { body }).wrap());
}

fn thread(ui: &mut Ui, doc: &Document, id: CommentId, root: &Comment, reply: &mut Option<Reply>, lang: Lang, out: &mut Vec<Change>) {
    let mut act = |command: Command| out.push(Change::Act(command.into()));
    ui.set_width(ui.available_width());
    message(ui, root);
    for answer in doc.comments.values().filter(|c| c.parent == Some(id)) {
        ui.add_space(4.0);
        ui.indent(("reply", id.0), |ui| message(ui, answer));
    }
    if let Some(Reply { text, fresh, .. }) = reply.as_mut().filter(|r| r.to == id) {
        let field = TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY).hint_text(lang.pick("Répondre", "Reply"));
        let response = ui.add(field);
        // The document has the keyboard until the field takes it.
        if std::mem::take(fresh) {
            response.request_focus();
        }
        let mut done = false;
        ui.horizontal(|ui| {
            let send = ui.add_enabled_ui(!text.trim().is_empty(), |ui| widgets::primary(ui, lang.pick("Répondre", "Reply"))).inner;
            if send.clicked() {
                act(Command::ReplyComment { to: id, text: text.trim().to_owned() });
                done = true;
            }
            done |= widgets::secondary(ui, lang.pick("Annuler", "Cancel")).clicked();
        });
        if done {
            *reply = None;
        }
        return;
    }
    ui.horizontal(|ui| {
        if icon_button(ui, Icon::Reply, lang.pick("Répondre au commentaire", "Reply to comment"), false).clicked() {
            *reply = Some(Reply { to: id, text: String::new(), fresh: true });
        }
        let resolve = lang.pick("Marquer comme résolu", "Mark as resolved");
        if icon_button(ui, Icon::Check, resolve, root.resolved).clicked() {
            act(Command::ResolveComment { id, resolved: !root.resolved });
        }
        if icon_button(ui, Icon::Trash2, lang.pick("Supprimer le commentaire", "Delete comment"), false).clicked() {
            act(Command::DeleteComment(id));
        }
    });
}

/// The answer being written to a comment.
pub struct Reply {
    to: CommentId,
    text: String,
    fresh: bool,
}

pub fn show(ui: &mut Ui, doc: &Document, reply: &mut Option<Reply>, lang: Lang, out: &mut Vec<Change>) {
    if doc.comments.is_empty() {
        return;
    }
    let p = palette(ui.ctx());
    widgets::caption(ui, lang.pick("Commentaires", "Comments"));
    let roots = doc.comments.iter().filter(|(_, c)| c.parent.is_none_or(|parent| !doc.comments.contains_key(&parent)));
    for (id, root) in roots {
        egui::Frame::new().fill(p.surface).stroke((1.0, p.border)).corner_radius(8).inner_margin(10).show(ui, |ui| {
            thread(ui, doc, *id, root, reply, lang, out);
        });
    }
}
