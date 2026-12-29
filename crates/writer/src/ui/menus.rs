//! The "Insert" and "Review" menus.

use super::Current;
use crate::action::Action;
use crate::i18n::Lang;
use crate::widgets;
use eframe::egui::Ui;
use lucide_icons::Icon;
use rt_document::{NoteKind, SectionStart};
use rt_editor::Command;

pub struct Switches {
    pub spelling: bool,
    pub autocorrect: bool,
    pub hyphenation: bool,
}

type Entry<'a> = (Icon, &'a str, &'a str, Action, bool);

fn groups(ui: &mut Ui, groups: Vec<Vec<Entry<'_>>>, lang: Lang, out: &mut Vec<Action>) {
    ui.set_width(300.0);
    for (i, entries) in groups.into_iter().enumerate() {
        if i > 0 {
            ui.separator();
        }
        for (icon, label, keys, action, on) in entries {
            let keys = if lang == Lang::En { keys.replace("Maj", "Shift").replace("Entrée", "Enter") } else { keys.to_owned() };
            let icon = if on { Icon::Check } else { icon };
            if widgets::menu_item(ui, Some(icon), label, &keys, on).clicked() {
                out.push(action);
            }
        }
    }
}

pub fn insert(ui: &mut Ui, lang: Lang, out: &mut Vec<Action>) {
    let e = |icon, fr: &'static str, en: &'static str, keys, action| (icon, lang.pick(fr, en), keys, action, false);
    let command = |c: Command| Action::from(c);
    let breaks = vec![
        e(Icon::SeparatorHorizontal, "Saut de page", "Page break", "Ctrl+Entrée", command(Command::PageBreak)),
        e(Icon::Columns2, "Saut de colonne", "Column break", "Ctrl+Maj+Entrée", command(Command::ColumnBreak)),
        e(Icon::FileStack, "Saut de section (page suivante)", "Section break (next page)", "", Action::SectionBreak(SectionStart::NewPage)),
        e(Icon::Rows2, "Saut de section (continu)", "Section break (continuous)", "", Action::SectionBreak(SectionStart::Continuous)),
    ];
    let margins = vec![
        e(Icon::PanelTop, "En-tête", "Header", "", Action::Margin { footer: false }),
        e(Icon::PanelBottom, "Pied de page", "Footer", "", Action::Margin { footer: true }),
        e(Icon::Hash, "Numéros de page", "Page numbers", "", Action::PageNumbers),
    ];
    let references = vec![
        e(Icon::Superscript, "Note de bas de page", "Footnote", "Ctrl+Alt+F", command(Command::InsertNote(NoteKind::Footnote))),
        e(Icon::SquareAsterisk, "Note de fin", "Endnote", "", command(Command::InsertNote(NoteKind::Endnote))),
        e(Icon::TableOfContents, "Table des matières", "Table of contents", "", Action::Toc),
        e(Icon::RefreshCw, "Actualiser la table des matières", "Update table of contents", "", Action::UpdateToc),
    ];
    let columns = vec![
        e(Icon::AlignJustify, "Une colonne", "One column", "", Action::Columns(1)),
        e(Icon::Columns2, "Deux colonnes", "Two columns", "", Action::Columns(2)),
        e(Icon::Columns3, "Trois colonnes", "Three columns", "", Action::Columns(3)),
    ];
    groups(ui, vec![breaks, margins, references, columns], lang, out);
}

pub fn review(ui: &mut Ui, current: &Current, switches: &Switches, lang: Lang, out: &mut Vec<Action>) {
    let e = |icon, fr: &'static str, en: &'static str, keys, action, on| (icon, lang.pick(fr, en), keys, action, on);
    let command = |c: Command| Action::from(c);
    let tracking = vec![
        e(Icon::PenLine, "Suivre les modifications", "Track changes", "Ctrl+Maj+E", Action::ToggleTracking, current.tracking),
        e(Icon::Check, "Accepter la sélection", "Accept selection", "", command(Command::AcceptChanges { all: false }), false),
        e(Icon::X, "Refuser la sélection", "Reject selection", "", command(Command::RejectChanges { all: false }), false),
        e(Icon::CheckCheck, "Tout accepter", "Accept all", "", command(Command::AcceptChanges { all: true }), false),
        e(Icon::Ban, "Tout refuser", "Reject all", "", command(Command::RejectChanges { all: true }), false),
    ];
    let notes = vec![e(Icon::MessageSquarePlus, "Commenter", "Comment", "Ctrl+Alt+M", Action::Comment, false)];
    let language = vec![
        e(Icon::SpellCheck, "Vérifier l’orthographe", "Check spelling", "", Action::ToggleSpelling, switches.spelling),
        e(Icon::WandSparkles, "Correction automatique", "AutoCorrect", "", Action::ToggleAutocorrect, switches.autocorrect),
        e(Icon::Minus, "Coupure des mots", "Hyphenation", "", Action::ToggleHyphenation, switches.hyphenation),
    ];
    groups(ui, vec![tracking, notes, language], lang, out);
}
