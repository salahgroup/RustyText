//! Starting documents offered by the welcome window.

use crate::i18n::Lang;
use rt_core::{Language, Length};
use rt_document::{Alignment, Block, Border, BorderStyle, Borders, Document, Paragraph, Position, Range, Table};
use rt_editor::{Command, Editor, ListKind};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Template {
    Blank,
    Letter,
    Report,
    Resume,
    Minutes,
}

pub const ALL: [Template; 5] = [Template::Blank, Template::Letter, Template::Report, Template::Resume, Template::Minutes];

impl Template {
    pub fn name(self, lang: Lang) -> &'static str {
        match self {
            Self::Blank => lang.pick("Document vierge", "Blank document"),
            Self::Letter => lang.pick("Lettre", "Letter"),
            Self::Report => lang.pick("Rapport", "Report"),
            Self::Resume => lang.pick("Curriculum vitæ", "Résumé"),
            Self::Minutes => lang.pick("Compte rendu", "Meeting minutes"),
        }
    }
}

struct Builder {
    blocks: Vec<Arc<Block>>,
    lang: Lang,
}

impl Builder {
    fn styled(&mut self, style: &str, fr: &str, en: &str) -> &mut Paragraph {
        let paragraph = Paragraph::styled(self.lang.pick(fr, en), style);
        self.blocks.push(Arc::new(Block::Paragraph(paragraph)));
        match self.blocks.last_mut().map(Arc::make_mut) {
            Some(Block::Paragraph(p)) => p,
            _ => unreachable!(),
        }
    }

    fn text(&mut self, fr: &str, en: &str) -> &mut Paragraph {
        self.styled("Normal", fr, en)
    }

    fn table(&mut self, rows: &[[(&str, &str); 3]]) {
        let mut table = Table::new(rows.len(), 3, Length::cm(16.0));
        let color = Some(rt_core::Color::rgb(0x80, 0x86, 0x90));
        let line = Some(Border { style: BorderStyle::Single, width: Length::pt(0.5), color, padding: Length::ZERO });
        table.props.borders = Borders { top: line, end: line, bottom: line, start: line, inside_horizontal: line, inside_vertical: line };
        for (i, (row, cells)) in table.rows.iter_mut().zip(rows).enumerate() {
            row.header = i == 0;
            for (cell, (fr, en)) in row.cells.iter_mut().zip(cells) {
                let mut p = Paragraph::new(self.lang.pick(fr, en));
                p.props.space_after = Some(Length::ZERO);
                if i == 0 {
                    cell.shading = Some(rt_document::Shading { fill: Some(rt_core::Color::rgb(0xe3, 0xe9, 0xfc)), ..Default::default() });
                    p.runs.iter_mut().for_each(|r| r.props.bold = Some(true));
                }
                cell.blocks = vec![Arc::new(Block::Paragraph(p))];
            }
        }
        self.blocks.push(Arc::new(Block::Table(table)));
    }
}

fn letter(b: &mut Builder) {
    b.text("Camille Martin", "Camille Martin").props.space_after = Some(Length::ZERO);
    b.text("12, rue des Lilas, 69003 Lyon", "12 Lilac Street, London N1 4AB").props.space_after = Some(Length::pt(30.0));
    b.text("Lyon, le 4 janvier 2027", "London, 4 January 2027").props.alignment = Some(Alignment::End);
    b.text("Objet : demande de rendez-vous", "Subject: request for a meeting").runs.iter_mut().for_each(|r| r.props.bold = Some(true));
    b.text("Madame, Monsieur,", "Dear Sir or Madam,");
    b.text(
        "Je souhaiterais vous rencontrer afin de vous présenter mon projet. Je reste disponible à la date qui vous conviendra le mieux.",
        "I would like to meet you to present my project. I remain available on whichever date suits you best.",
    )
    .props
    .alignment = Some(Alignment::Justify);
    b.text("Je vous prie d’agréer, Madame, Monsieur, l’expression de mes salutations distinguées.", "Yours faithfully,");
    b.text("Camille Martin", "Camille Martin").props.space_before = Some(Length::pt(30.0));
}

fn report(b: &mut Builder) {
    b.styled("Title", "Rapport annuel", "Annual report");
    b.styled("Subtitle", "Résultats, faits marquants et perspectives", "Results, highlights and outlook");
    b.styled("Heading1", "Synthèse", "Summary");
    b.text(
        "L’année a été marquée par une progression régulière de l’activité et par le lancement de deux nouveaux services. Les équipes ont tenu leurs engagements tout en améliorant la qualité perçue par nos clients.",
        "The year saw steady growth and the launch of two new services. The teams met their commitments while improving the quality our customers experience.",
    )
    .props
    .alignment = Some(Alignment::Justify);
    b.styled("Heading2", "Faits marquants", "Highlights");
    b.text("Ouverture d’une antenne à Nantes", "A new office opened in Nantes");
    b.text("Délai moyen de réponse réduit de moitié", "Average response time cut in half");
    b.text("Migration complète vers des formats ouverts", "Full migration to open formats");
    b.styled("Heading2", "Chiffres clés", "Key figures");
    b.table(&[
        [("Indicateur", "Indicator"), ("2025", "2025"), ("2026", "2026")],
        [("Clients actifs", "Active customers"), ("1 240", "1,240"), ("1 610", "1,610")],
        [("Satisfaction", "Satisfaction"), ("87 %", "87%"), ("93 %", "93%")],
    ]);
    b.styled("Heading1", "Perspectives", "Outlook");
    b.text(
        "La priorité de l’an prochain est de consolider ces acquis : documenter nos méthodes, former les nouveaux arrivants et ouvrir nos outils aux partenaires.",
        "Next year’s priority is to consolidate: document our methods, train newcomers and open our tools to partners.",
    );
    b.styled("Quote", "« Faire simple, et le faire bien. »", "“Keep it simple, and do it well.”");
}

fn resume(b: &mut Builder) {
    b.styled("Title", "Camille Martin", "Camille Martin");
    b.styled("Subtitle", "Cheffe de projet · Lyon", "Project manager · London");
    b.styled("Heading1", "Expérience", "Experience");
    b.styled("Heading3", "Responsable de projet, Atelier Nord (2022–2026)", "Project lead, North Workshop (2022–2026)");
    b.text("Pilotage d’une équipe de six personnes et de douze projets par an.", "Led a team of six and twelve projects a year.");
    b.styled("Heading1", "Formation", "Education");
    b.text("Master en gestion de projet, université Lyon 2", "MSc in project management, University of London");
    b.styled("Heading1", "Compétences", "Skills");
    b.text("Planification, animation d’équipe, rédaction, anglais courant", "Planning, team leadership, writing, fluent French");
}

fn minutes(b: &mut Builder) {
    b.styled("Title", "Compte rendu de réunion", "Meeting minutes");
    b.styled("Subtitle", "Lundi 4 janvier 2027", "Monday 4 January 2027");
    b.styled("Heading2", "Présents", "Present");
    b.text("Camille, Dominique, Sacha", "Camille, Dominique, Sacha");
    b.styled("Heading2", "Décisions", "Decisions");
    b.text("Le calendrier est validé.", "The schedule is approved.");
    b.styled("Heading2", "Actions", "Actions");
    b.table(&[
        [("Action", "Action"), ("Responsable", "Owner"), ("Échéance", "Due")],
        [("Envoyer le devis", "Send the quote"), ("Sacha", "Sacha"), ("8 janv.", "8 Jan")],
    ]);
}

pub fn build(template: Template, lang: Lang) -> Document {
    let mut b = Builder { blocks: Vec::new(), lang };
    match template {
        Template::Blank => {}
        Template::Letter => letter(&mut b),
        Template::Report => report(&mut b),
        Template::Resume => resume(&mut b),
        Template::Minutes => minutes(&mut b),
    }
    let mut doc = Document::new();
    doc.settings.language = Language(lang.pick("fr-FR", "en-GB").into());
    if !b.blocks.is_empty() {
        if !matches!(b.blocks.last().map(|b| &**b), Some(Block::Paragraph(_))) {
            b.text("", "");
        }
        if let Some(section) = doc.sections.first_mut() {
            section.blocks = b.blocks;
        }
    }
    if template == Template::Report {
        // The three lines under "Highlights" form a bulleted list.
        let mut editor = Editor::new(doc);
        editor.select(Range { anchor: Position::body(5, 0), head: Position::body(7, 0) });
        editor.run(Command::ToggleList(ListKind::Bullets));
        doc = editor.document;
    }
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_builds_and_ends_with_a_paragraph() {
        for lang in [Lang::Fr, Lang::En] {
            for template in ALL {
                let doc = build(template, lang);
                assert!(doc.sections[0].blocks.last().is_some_and(|b| b.as_paragraph().is_some()));
            }
        }
        let report = build(Template::Report, Lang::Fr);
        let listed = crate::text::paragraphs(&report).iter().filter(|(_, p)| report.list_of(p).is_some()).count();
        assert_eq!(listed, 3);
    }
}
