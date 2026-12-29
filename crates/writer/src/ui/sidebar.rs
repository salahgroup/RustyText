//! Side panel: properties of the paragraph, styles, outline and comments.

use super::{Current, toolbar};
use crate::action::Action;
use crate::i18n::Lang;
use crate::session::Session;
use crate::text;
use crate::theme::{self, palette};
use crate::widgets;
use eframe::egui::{self, DragValue, FontId, RichText, Sense, Ui, vec2};
use rt_core::Length;
use rt_document::{ParaProps, Position};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Properties,
    Styles,
    Outline,
}

pub enum Change {
    Act(Action),
    Paragraph(Box<ParaProps>),
    Jump(Position),
}

fn tabs(ui: &mut Ui, tab: &mut Tab, lang: Lang) {
    let p = palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let width = (ui.available_width() - 4.0) / 3.0;
        for (value, name) in [
            (Tab::Properties, lang.pick("Propriétés", "Properties")),
            (Tab::Styles, lang.pick("Styles", "Styles")),
            (Tab::Outline, lang.pick("Plan", "Outline")),
        ] {
            let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, *tab == value, name));
            let color = if *tab == value { p.text } else { p.muted };
            let hover = ui.ctx().animate_bool(response.id, response.hovered());
            ui.painter().rect_filled(rect, 7.0, p.hover.gamma_multiply(hover));
            let font = FontId::new(14.5, if *tab == value { theme::bold() } else { egui::FontFamily::Proportional });
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, name, font, color);
            let line = ui.ctx().animate_bool(response.id.with("line"), *tab == value);
            let under = egui::Rect::from_center_size(rect.center_bottom(), vec2(rect.width() * 0.6 * line, 2.5));
            ui.painter().rect_filled(under, 2.0, p.accent);
            if response.clicked() {
                *tab = value;
            }
        }
    });
    ui.add_space(4.0);
}

/// A label and a number field in the unit of the interface.
fn measure(ui: &mut Ui, label: &str, value: f64, range: std::ops::RangeInclusive<f64>, unit: &str, lang: Lang) -> Option<f64> {
    let mut edited = value;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let field = DragValue::new(&mut edited)
                .range(range)
                .speed(0.05)
                .suffix(format!(" {unit}"))
                .max_decimals(2)
                .custom_formatter(|v, _| format!("{}", (v * 100.0).round() / 100.0).replace('.', lang.pick(",", ".")))
                .custom_parser(|s| s.trim().replace(',', ".").parse().ok());
            changed = ui.add_sized(vec2(92.0, 26.0), field).changed();
        });
    });
    changed.then_some(edited)
}

fn properties(ui: &mut Ui, current: &Current, lang: Lang, out: &mut Vec<Change>) {
    let para = &current.para;
    widgets::caption(ui, lang.pick("Retraits", "Indents"));
    let mut indent = |ui: &mut Ui, label, value: Length, set: fn(Length) -> ParaProps| {
        if let Some(v) = measure(ui, label, value.to_cm(), -5.0..=15.0, "cm", lang) {
            out.push(Change::Paragraph(Box::new(set(Length::cm(v)))));
        }
    };
    indent(ui, lang.pick("À gauche", "Left"), para.indent_start, |v| ParaProps { indent_start: Some(v), ..Default::default() });
    indent(ui, lang.pick("À droite", "Right"), para.indent_end, |v| ParaProps { indent_end: Some(v), ..Default::default() });
    indent(ui, lang.pick("Première ligne", "First line"), para.indent_first, |v| ParaProps {
        indent_first: Some(v),
        ..Default::default()
    });
    widgets::caption(ui, lang.pick("Espacement", "Spacing"));
    if let Some(v) = measure(ui, lang.pick("Avant", "Before"), para.space_before.to_pt(), 0.0..=200.0, "pt", lang) {
        out.push(Change::Paragraph(Box::new(ParaProps { space_before: Some(Length::pt(v)), ..Default::default() })));
    }
    if let Some(v) = measure(ui, lang.pick("Après", "After"), para.space_after.to_pt(), 0.0..=200.0, "pt", lang) {
        out.push(Change::Paragraph(Box::new(ParaProps { space_after: Some(Length::pt(v)), ..Default::default() })));
    }
    if let Some(spacing) = current.spacing
        && let Some(v) = measure(ui, lang.pick("Interligne", "Line spacing"), spacing, 0.5..=5.0, "×", lang)
    {
        out.push(Change::Act(Action::Spacing(v)));
    }
    widgets::caption(ui, lang.pick("Enchaînements", "Pagination"));
    let mut check = |ui: &mut Ui, label: &str, value: bool, set: fn(bool) -> ParaProps| {
        let mut v = value;
        if ui.checkbox(&mut v, label).changed() {
            out.push(Change::Paragraph(Box::new(set(v))));
        }
    };
    check(ui, lang.pick("Solidaire du suivant", "Keep with next"), para.keep_with_next, |v| ParaProps {
        keep_with_next: Some(v),
        ..Default::default()
    });
    check(ui, lang.pick("Lignes solidaires", "Keep lines together"), para.keep_together, |v| ParaProps {
        keep_together: Some(v),
        ..Default::default()
    });
    check(ui, lang.pick("Saut de page avant", "Page break before"), para.page_break_before, |v| ParaProps {
        page_break_before: Some(v),
        ..Default::default()
    });
    if current.in_table {
        ui.add_space(8.0);
        ui.label(RichText::new(lang.pick("Curseur dans un tableau (Tab : cellule suivante)", "In a table (Tab: next cell)")).size(13.0));
    }
}

fn outline(ui: &mut Ui, headings: &[text::Heading], caret: &Position, lang: Lang, out: &mut Vec<Change>) {
    if headings.is_empty() {
        ui.add_space(12.0);
        ui.label(
            RichText::new(
                lang.pick("Les paragraphes en style « Titre » apparaîtront ici.", "Paragraphs in a “Heading” style will show up here."),
            )
            .color(palette(ui.ctx()).muted),
        );
        return;
    }
    let here = headings.iter().rposition(|h| h.at.compare(caret) != Some(std::cmp::Ordering::Greater));
    for (i, heading) in headings.iter().enumerate() {
        let indent = f32::from(heading.level.saturating_sub(1).min(5)) * 14.0;
        if heading_row(ui, &heading.title, indent, heading.level == 1, here == Some(i)) {
            out.push(Change::Jump(heading.at.clone()));
        }
    }
}

/// One line of the outline, cut at the edge of the panel.
fn heading_row(ui: &mut Ui, title: &str, indent: f32, strong: bool, here: bool) -> bool {
    let p = palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 29.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, here, title));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let fill = if here { p.accent_soft } else { p.hover.gamma_multiply(hover) };
    ui.painter().rect_filled(rect, 6.0, fill);
    let family = if strong { theme::bold() } else { egui::FontFamily::Proportional };
    let at = rect.left_center() + vec2(8.0 + indent, 0.0);
    ui.painter().with_clip_rect(rect).text(at, egui::Align2::LEFT_CENTER, title, FontId::new(15.0, family), p.text);
    response.on_hover_text(title).clicked()
}

/// What the panel keeps from one frame to the next.
pub struct State<'a> {
    pub tab: &'a mut Tab,
    pub reply: &'a mut Option<super::Reply>,
    /// Headings of a version of the document.
    pub outline: &'a mut (u64, Vec<text::Heading>),
}

pub fn show(ui: &mut Ui, state: State<'_>, session: &Session, current: &Current, lang: Lang) -> Vec<Change> {
    let State { tab, reply, outline: cache } = state;
    let (doc, version, caret) = (session.doc(), session.version, &session.range().head.clone());

    let mut out = Vec::new();
    tabs(ui, tab, lang);
    egui::ScrollArea::vertical().id_salt("side").auto_shrink(false).show(ui, |ui| {
        ui.set_width(ui.available_width() - 6.0);
        match tab {
            Tab::Properties => {
                super::comments::show(ui, doc, reply, lang, &mut out);
                properties(ui, current, lang, &mut out);
                if let Some(url) = doc.paragraph(caret).and_then(|p| {
                    p.marks.iter().find_map(|m| match &m.kind {
                        rt_document::MarkKind::Link { url, .. } if m.range.start <= caret.offset && caret.offset <= m.range.end => {
                            Some(url.clone())
                        }
                        _ => None,
                    })
                }) {
                    widgets::caption(ui, lang.pick("Lien", "Link"));
                    ui.hyperlink(url);
                }
                if let Some(rt_document::Inline::Note(id)) = text::inline_before(doc, caret)
                    && let Some(note) = doc.notes.get(id)
                {
                    widgets::caption(ui, lang.pick("Note", "Note"));
                    ui.label(text::blocks_text(&note.blocks));
                }
            }
            Tab::Styles => {
                ui.add_space(6.0);
                for (id, name) in toolbar::offered_styles(doc) {
                    if toolbar::style_preview(ui, doc, &id, &lang.style_name(&id.0, &name), current.style.as_ref() == Some(&id)).clicked() {
                        out.push(Change::Act(Action::Style(id)));
                    }
                }
            }
            Tab::Outline => {
                if cache.0 != version {
                    *cache = (version, text::outline(doc));
                }
                outline(ui, &cache.1, caret, lang, &mut out);
            }
        }
    });
    out
}
