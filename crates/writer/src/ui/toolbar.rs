//! The formatting bar.

use super::Current;
use crate::action::Action;
use crate::i18n::Lang;
use crate::theme::{self, palette};
use crate::widgets::{self, icon_button};
use eframe::egui::{self, Color32, FontFamily, FontId, Popup, PopupCloseBehavior, Response, Ui, vec2};
use lucide_icons::Icon;
use rt_document::{Alignment, Document, StyleId, StyleKind};
use rt_editor::{Command, ListKind};

pub const SIZES: [f64; 17] = [8.0, 9.0, 10.0, 10.5, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 28.0, 36.0, 48.0, 60.0, 72.0];

/// Paragraph styles offered, in the order writers expect.
pub fn offered_styles(doc: &Document) -> Vec<(StyleId, String)> {
    const FIRST: [&str; 9] = ["Normal", "Title", "Subtitle", "Heading1", "Heading2", "Heading3", "Heading4", "Quote", "Code"];
    const HIDDEN: [&str; 8] = ["Heading5", "Heading6", "Heading7", "Heading8", "Heading9", "Header", "Footer", "FootnoteText"];
    let styles = &doc.styles.styles;
    let first = FIRST.iter().filter_map(|id| styles.get_key_value(&StyleId::from(*id)));
    let others = styles.iter().filter(|(id, _)| !FIRST.contains(&id.0.as_str()) && !HIDDEN.contains(&id.0.as_str()));
    first.chain(others).filter(|(_, s)| s.kind == StyleKind::Paragraph && !s.hidden).map(|(id, s)| (id.clone(), s.name.clone())).collect()
}

/// A line showing a style the way it will look, only smaller.
pub fn style_preview(ui: &mut Ui, doc: &Document, id: &StyleId, name: &str, selected: bool) -> Response {
    let sample = rt_document::Paragraph::styled("", id.clone());
    let format = doc.mark_format(&sample);
    let family = if format.bold {
        theme::bold()
    } else if format.font.contains("Serif") {
        theme::serif()
    } else {
        FontFamily::Proportional
    };
    let size = (format.size.to_pt() as f32 * 0.55 + 9.0).clamp(13.0, 24.0);
    let p = palette(ui.ctx());
    // Dark style colours would vanish on the dark theme.
    let color = match format.color {
        Some(c) if ui.ctx().theme() == egui::Theme::Light => Color32::from_rgb(c.r, c.g, c.b),
        Some(c) if c != rt_core::Color::BLACK => Color32::from_rgb(c.r / 2 + 127, c.g / 2 + 127, c.b / 2 + 127),
        _ => p.text,
    };
    let text = egui::RichText::new(name).font(FontId::new(size, family)).color(color);
    let text = if format.italic { text.italics() } else { text };
    let button = egui::Button::new(text).selected(selected).frame_when_inactive(selected).min_size(vec2(230.0, 34.0));
    let response = ui.add(button);
    if response.clicked() {
        ui.close();
    }
    response
}

fn popup<R>(anchor: &Response, content: impl FnOnce(&mut Ui) -> R) {
    Popup::menu(anchor).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(content);
}

fn styles(ui: &mut Ui, doc: &Document, current: &Current, lang: Lang, out: &mut Vec<Action>) {
    let shown = current
        .style
        .as_ref()
        .map_or_else(String::new, |id| lang.style_name(&id.0, doc.styles.styles.get(id).map_or(id.0.as_str(), |s| s.name.as_str())));
    let anchor = widgets::dropdown(ui, &shown, 148.0, lang.pick("Style de paragraphe", "Paragraph style"));
    popup(&anchor, |ui| {
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            for (id, name) in offered_styles(doc) {
                if style_preview(ui, doc, &id, &lang.style_name(&id.0, &name), current.style.as_ref() == Some(&id)).clicked() {
                    out.push(Action::Style(id));
                }
            }
        });
    });
}

fn fonts(ui: &mut Ui, current: &Current, families: &[String], lang: Lang, out: &mut Vec<Action>) {
    let value = current.font.clone().unwrap_or_default();
    let anchor = widgets::dropdown(ui, &value, 140.0, lang.pick("Police", "Font"));
    popup(&anchor, |ui| {
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            ui.set_min_width(200.0);
            for family in families {
                if widgets::menu_item(ui, None, family, "", *family == value).clicked() {
                    out.push(Action::Font(family.clone()));
                }
            }
        });
    });
    let size = current.size.map_or(String::new(), |s| format!("{}", (s * 10.0).round() / 10.0));
    let anchor = widgets::dropdown(ui, &size, 62.0, lang.pick("Taille", "Size"));
    popup(&anchor, |ui| {
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            ui.set_width(70.0);
            for s in SIZES {
                if widgets::menu_item(ui, None, &s.to_string(), "", current.size == Some(s)).clicked() {
                    out.push(Action::Size(s));
                }
            }
        });
    });
}

fn color_button(ui: &mut Ui, icon: Icon, name: &str, none: &str, shown: Option<rt_core::Color>) -> Option<Option<rt_core::Color>> {
    let response = icon_button(ui, icon, name, false);
    let bar = egui::Rect::from_center_size(response.rect.center_bottom() - vec2(0.0, 4.5), vec2(18.0, 3.5));
    let color = shown.map_or(palette(ui.ctx()).border, |c| Color32::from_rgb(c.r, c.g, c.b));
    ui.painter().rect_filled(bar, 2.0, color);
    let mut picked = None;
    popup(&response, |ui| picked = widgets::color_grid(ui, none));
    picked
}

fn characters(ui: &mut Ui, current: &Current, lang: Lang, out: &mut Vec<Action>) {
    let buttons = [
        (Icon::Bold, lang.pick("Gras (Ctrl+B)", "Bold (Ctrl+B)"), current.bold, Action::Bold),
        (Icon::Italic, lang.pick("Italique (Ctrl+I)", "Italic (Ctrl+I)"), current.italic, Action::Italic),
        (Icon::Underline, lang.pick("Souligné (Ctrl+U)", "Underline (Ctrl+U)"), current.underline, Action::Underline),
        (Icon::Strikethrough, lang.pick("Barré", "Strikethrough"), current.strike, Action::Strike),
    ];
    for (icon, name, on, action) in buttons {
        if icon_button(ui, icon, name, on).clicked() {
            out.push(action);
        }
    }
    let automatic = lang.pick("Automatique", "Automatic");
    if let Some(color) = color_button(ui, Icon::Baseline, lang.pick("Couleur du texte", "Text colour"), automatic, current.color) {
        out.push(Action::Color(color));
    }
    let none = lang.pick("Aucun surlignage", "No highlight");
    if let Some(color) = color_button(ui, Icon::Highlighter, lang.pick("Surlignage", "Highlight"), none, current.highlight) {
        out.push(Action::Highlight(color));
    }
}

fn paragraphs(ui: &mut Ui, current: &Current, lang: Lang, out: &mut Vec<Action>) {
    let alignments = [
        (Icon::TextAlignStart, lang.pick("Aligner à gauche", "Align left"), Alignment::Start),
        (Icon::TextAlignCenter, lang.pick("Centrer", "Centre"), Alignment::Center),
        (Icon::TextAlignEnd, lang.pick("Aligner à droite", "Align right"), Alignment::End),
        (Icon::TextAlignJustify, lang.pick("Justifier", "Justify"), Alignment::Justify),
    ];
    for (icon, name, alignment) in alignments {
        if icon_button(ui, icon, name, current.alignment == Some(alignment)).clicked() {
            out.push(Action::Align(alignment));
        }
    }
    let spacing = icon_button(ui, Icon::ListChevronsUpDown, lang.pick("Interligne", "Line spacing"), false);
    popup(&spacing, |ui| {
        ui.set_width(150.0);
        for value in [1.0, 1.08, 1.15, 1.5, 2.0] {
            let label = format!("{value}").replace('.', lang.pick(",", "."));
            if widgets::menu_item(ui, None, &label, "", current.spacing.is_some_and(|k| (k - value).abs() < 0.001)).clicked() {
                out.push(Action::Spacing(value));
            }
        }
    });
    widgets::divider(ui);
    let lists = [
        (Icon::List, lang.pick("Puces", "Bullets"), ListKind::Bullets),
        (Icon::ListOrdered, lang.pick("Numérotation", "Numbering"), ListKind::Numbers),
    ];
    for (icon, name, kind) in lists {
        if icon_button(ui, icon, name, current.list == Some(kind)).clicked() {
            out.push(Action::List(kind));
        }
    }
    if icon_button(ui, Icon::ListIndentDecrease, lang.pick("Diminuer le retrait", "Decrease indent"), false).clicked() {
        out.push(Action::Indent(false));
    }
    if icon_button(ui, Icon::ListIndentIncrease, lang.pick("Augmenter le retrait", "Increase indent"), false).clicked() {
        out.push(Action::Indent(true));
    }
}

fn insertions(ui: &mut Ui, lang: Lang, out: &mut Vec<Action>) {
    let table = icon_button(ui, Icon::Table, lang.pick("Tableau", "Table"), false);
    popup(&table, |ui| {
        let pick = widgets::table_grid(ui, |r, c| match (r, c) {
            (0, _) => lang.pick("Choisir la taille", "Choose a size").to_owned(),
            _ => format!("{r} × {c}"),
        });
        if let Some((rows, columns)) = pick {
            out.push(Command::InsertTable { rows, columns }.into());
        }
    });
    let buttons = [
        (Icon::Image, lang.pick("Image", "Picture"), Action::Picture),
        (Icon::Link, lang.pick("Lien (Ctrl+K)", "Link (Ctrl+K)"), Action::Link),
        (Icon::Superscript, lang.pick("Note de bas de page", "Footnote"), Command::InsertNote(rt_document::NoteKind::Footnote).into()),
        (Icon::MessageSquarePlus, lang.pick("Commentaire", "Comment"), Action::Comment),
    ];
    for (icon, name, action) in buttons {
        if icon_button(ui, icon, name, false).clicked() {
            out.push(action);
        }
    }
}

/// Keeps a group of controls together when the bar wraps.
fn group(ui: &mut Ui, width: f32, content: impl FnOnce(&mut Ui)) {
    if ui.available_size_before_wrap().x < width {
        ui.end_row();
    }
    content(ui);
}

pub fn show(ui: &mut Ui, doc: &Document, current: &Current, families: &[String], lang: Lang) -> Vec<Action> {
    let mut out = Vec::new();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
        group(ui, 160.0, |ui| styles(ui, doc, current, lang, &mut out));
        group(ui, 220.0, |ui| {
            widgets::divider(ui);
            fonts(ui, current, families, lang, &mut out);
        });
        group(ui, 210.0, |ui| {
            widgets::divider(ui);
            characters(ui, current, lang, &mut out);
        });
        group(ui, 340.0, |ui| {
            widgets::divider(ui);
            paragraphs(ui, current, lang, &mut out);
        });
        group(ui, 180.0, |ui| {
            widgets::divider(ui);
            insertions(ui, lang, &mut out);
        });
    });
    out
}
