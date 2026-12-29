//! Page setup, properties, PDF export and the questions about unsaved work.

use super::{Outcome, Pending, answer, title};
use crate::i18n::Lang;
use crate::theme::palette;
use crate::widgets;
use eframe::egui::{self, ComboBox, DragValue, RichText, TextEdit, Ui};
use rt_core::{Length, Size};
use rt_document::{Metadata, Orientation, PageSetup};

/// Name, width and height in millimetres.
const PAPERS: [(&str, f64, f64); 5] =
    [("A4", 210.0, 297.0), ("A3", 297.0, 420.0), ("A5", 148.0, 210.0), ("Letter", 215.9, 279.4), ("Legal", 215.9, 355.6)];

pub struct PageForm {
    pub setup: PageSetup,
}

impl PageForm {
    fn paper(&self) -> Option<usize> {
        let short = self.setup.size.width.min(self.setup.size.height);
        let long = self.setup.size.width.max(self.setup.size.height);
        PAPERS
            .iter()
            .position(|(_, w, h)| (short - Length::mm(*w)).abs() < Length::mm(1.0) && (long - Length::mm(*h)).abs() < Length::mm(1.0))
    }

    pub fn set_orientation(&mut self, to: Orientation) {
        if self.setup.orientation() != to {
            self.setup.size = Size::new(self.setup.size.height, self.setup.size.width);
        }
    }

    pub fn set_paper(&mut self, index: usize) {
        let Some((_, w, h)) = PAPERS.get(index) else { return };
        let turned = self.setup.orientation() == Orientation::Landscape;
        let size = Size::new(Length::mm(*w), Length::mm(*h));
        self.setup.size = if turned { Size::new(size.height, size.width) } else { size };
    }

    /// Whether there is room left for text.
    pub fn valid(&self) -> bool {
        let m = &self.setup.margins;
        self.setup.text_width() >= Length::cm(2.0) && self.setup.size.height - m.top - m.bottom >= Length::cm(2.0)
    }
}

fn centimetres(ui: &mut Ui, label: &str, value: &mut Length) {
    ui.label(label);
    let mut cm = value.to_cm();
    if ui.add(DragValue::new(&mut cm).range(0.0..=20.0).speed(0.05).suffix(" cm").max_decimals(2)).changed() {
        *value = Length::cm(cm);
    }
}

pub(super) fn page(ui: &mut Ui, form: &mut PageForm, lang: Lang) -> Outcome {
    let closed = title(ui, lang.pick("Format de page", "Page setup"), lang);
    egui::Grid::new("page").num_columns(4).spacing([14.0, 10.0]).show(ui, |ui| {
        ui.label(lang.pick("Papier", "Paper"));
        let current = form.paper().and_then(|i| PAPERS.get(i)).map_or(lang.pick("Personnalisé", "Custom"), |p| p.0);
        ComboBox::from_id_salt("paper").selected_text(current).show_ui(ui, |ui| {
            for (i, (name, ..)) in PAPERS.iter().enumerate() {
                if ui.selectable_label(form.paper() == Some(i), *name).clicked() {
                    form.set_paper(i);
                }
            }
        });
        ui.end_row();
        ui.label(lang.pick("Orientation", "Orientation"));
        for (value, name) in [(Orientation::Portrait, "Portrait"), (Orientation::Landscape, lang.pick("Paysage", "Landscape"))] {
            if ui.radio(form.setup.orientation() == value, name).clicked() {
                form.set_orientation(value);
            }
        }
        ui.end_row();
        let m = &mut form.setup.margins;
        centimetres(ui, lang.pick("Haut", "Top"), &mut m.top);
        centimetres(ui, lang.pick("Bas", "Bottom"), &mut m.bottom);
        ui.end_row();
        centimetres(ui, lang.pick("Gauche", "Left"), &mut m.left);
        centimetres(ui, lang.pick("Droite", "Right"), &mut m.right);
        ui.end_row();
    });
    if !form.valid() {
        let text = lang.pick("Les marges ne laissent plus de place au texte.", "The margins leave no room for text.");
        ui.label(RichText::new(text).color(palette(ui.ctx()).danger));
    }
    let (ok, cancel) = answer(ui, lang.pick("Appliquer", "Apply"), lang, form.valid());
    match () {
        () if ok => Outcome::Page(Box::new(form.setup.clone())),
        () if cancel || closed => Outcome::Cancel,
        () => Outcome::Keep,
    }
}

pub(super) fn properties(ui: &mut Ui, meta: &mut Metadata, lang: Lang) -> Outcome {
    let closed = title(ui, lang.pick("Propriétés du document", "Document properties"), lang);
    let mut keywords = meta.keywords.join(", ");
    egui::Grid::new("meta").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
        for (label, value) in [
            (lang.pick("Titre", "Title"), &mut meta.title),
            (lang.pick("Sujet", "Subject"), &mut meta.subject),
            (lang.pick("Auteur", "Author"), &mut meta.author),
            (lang.pick("Description", "Description"), &mut meta.description),
        ] {
            ui.label(label);
            ui.add(TextEdit::singleline(value).desired_width(300.0).margin(6.0));
            ui.end_row();
        }
        ui.label(lang.pick("Mots-clés", "Keywords"));
        if ui.add(TextEdit::singleline(&mut keywords).desired_width(300.0).margin(6.0)).changed() {
            meta.keywords = keywords.split(',').map(|k| k.trim_start().to_owned()).collect();
        }
        ui.end_row();
    });
    let (ok, cancel) = answer(ui, "OK", lang, true);
    match () {
        () if ok => {
            let mut meta = Box::new(meta.clone());
            meta.keywords = meta.keywords.iter().map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()).collect();
            Outcome::Properties(meta)
        }
        () if cancel || closed => Outcome::Cancel,
        () => Outcome::Keep,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PdfForm {
    pub archive: bool,
    pub bookmarks: bool,
}

pub(super) fn pdf(ui: &mut Ui, form: &mut PdfForm, lang: Lang) -> Outcome {
    let closed = title(ui, lang.pick("Exporter en PDF", "Export to PDF"), lang);
    ui.checkbox(&mut form.bookmarks, lang.pick("Créer les signets à partir des titres", "Make bookmarks from the headings"));
    ui.checkbox(&mut form.archive, lang.pick("Format d’archivage (PDF/A-2b)", "Archival format (PDF/A-2b)"));
    let (ok, cancel) = answer(ui, lang.pick("Exporter…", "Export…"), lang, true);
    match () {
        () if ok => Outcome::Pdf(*form),
        () if cancel || closed => Outcome::Cancel,
        () => Outcome::Keep,
    }
}

pub(super) fn unsaved(ui: &mut Ui, pending: &Pending, lang: Lang) -> Outcome {
    let mut outcome = Outcome::Keep;
    ui.heading(lang.pick("Enregistrer les modifications ?", "Save your changes?"));
    ui.add_space(8.0);
    ui.label(lang.pick("Sans enregistrement, elles seront perdues.", "If you don’t save, they will be lost."));
    ui.add_space(16.0);
    super::row(ui, |ui| {
        if widgets::primary(ui, lang.pick("Enregistrer", "Save")).clicked() {
            outcome = Outcome::SaveThen(pending.clone());
        }
        if widgets::secondary(ui, lang.pick("Annuler", "Cancel")).clicked() {
            outcome = Outcome::Cancel;
        }
        if widgets::secondary(ui, lang.pick("Ne pas enregistrer", "Don’t save")).clicked() {
            outcome = Outcome::DiscardThen(pending.clone());
        }
    });
    outcome
}

pub(super) fn recover(ui: &mut Ui, found: &[crate::recovery::Found], lang: Lang) -> Outcome {
    let mut outcome = Outcome::Keep;
    ui.heading(lang.pick("Récupérer votre travail ?", "Recover your work?"));
    ui.add_space(8.0);
    ui.label(
        lang.pick(
            "RustyText s’est arrêté avant l’enregistrement de ces documents :",
            "RustyText stopped before these documents were saved:",
        ),
    );
    for item in found {
        ui.label(RichText::new(format!("• {}", item.snapshot.name)).color(palette(ui.ctx()).muted));
    }
    ui.add_space(16.0);
    super::row(ui, |ui| {
        if widgets::primary(ui, lang.pick("Récupérer", "Recover")).clicked() {
            outcome = Outcome::Recover(found.to_vec(), true);
        }
        if widgets::secondary(ui, lang.pick("Supprimer", "Discard")).clicked() {
            outcome = Outcome::Recover(found.to_vec(), false);
        }
    });
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_and_orientation_combine() {
        let mut form = PageForm { setup: PageSetup::default() };
        assert_eq!(form.paper(), Some(0));
        form.set_orientation(Orientation::Landscape);
        form.set_paper(1);
        assert_eq!((form.paper(), form.setup.orientation()), (Some(1), Orientation::Landscape));
        form.setup.margins.left = Length::cm(40.0);
        assert!(!form.valid());
    }
}
