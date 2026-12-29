//! Carrying out an [`Action`].

use super::{App, untitled};
use crate::action::Action;
use crate::dialogs::{Dialog, PageForm, PdfForm, Pending};
use crate::ui::{Current, sidebar};
use crate::view::zones;
use eframe::egui;
use rt_core::Length;
use rt_document::{
    CharProps, Field, FieldKind, HeaderVariant, LineSpacing, ParaProps, Range, Step, Story, Underline, UnderlineStyle, VerticalPosition,
};
use rt_editor::Command;

impl App {
    fn format(&mut self, props: CharProps) {
        self.session.run(Command::Format(props));
    }

    pub(crate) fn paragraph_props(&mut self, props: ParaProps) {
        self.session.run(Command::Paragraph(props));
    }

    fn set_size(&mut self, size: f64) {
        self.format(CharProps { size: Some(Length::pt(size.clamp(1.0, 999.0))), ..Default::default() });
    }

    fn formatting(&mut self, action: &Action) -> bool {
        let now = Current::read(&self.session);
        match action {
            Action::Bold => self.format(CharProps { bold: Some(!now.bold), ..Default::default() }),
            Action::Italic => self.format(CharProps { italic: Some(!now.italic), ..Default::default() }),
            Action::Underline => {
                let style = if now.underline { UnderlineStyle::None } else { UnderlineStyle::Single };
                self.format(CharProps { underline: Some(Underline { style, color: None, words_only: false }), ..Default::default() });
            }
            Action::Strike => self.format(CharProps { strike: Some(!now.strike), ..Default::default() }),
            Action::Superscript | Action::Subscript => {
                let (on, to) = if *action == Action::Superscript {
                    (now.superscript, VerticalPosition::Superscript)
                } else {
                    (now.subscript, VerticalPosition::Subscript)
                };
                let position = if on { VerticalPosition::Baseline } else { to };
                self.format(CharProps { position: Some(position), ..Default::default() });
            }
            Action::Font(name) => self.format(CharProps { font: Some(name.clone()), ..Default::default() }),
            Action::Size(size) => self.set_size(*size),
            Action::Grow(by) => self.set_size(now.size.unwrap_or(11.0) + by),
            Action::Color(color) => self.format(CharProps { color: Some(*color), ..Default::default() }),
            Action::Highlight(color) => self.format(CharProps { highlight: Some(*color), ..Default::default() }),
            Action::Align(alignment) => self.paragraph_props(ParaProps { alignment: Some(*alignment), ..Default::default() }),
            Action::Spacing(k) => {
                self.paragraph_props(ParaProps { line_spacing: Some(LineSpacing::Proportional(*k)), ..Default::default() });
            }
            Action::Style(id) => {
                self.session.run(Command::Style(id.clone()));
            }
            Action::ClearFormat => {
                self.session.run(Command::ClearFormatting);
            }
            Action::List(kind) => {
                self.session.run(Command::ToggleList(*kind));
            }
            Action::Indent(deeper) => self.indent(*deeper, &now),
            _ => return false,
        }
        true
    }

    /// A list item changes level; other paragraphs move by half an inch.
    fn indent(&mut self, deeper: bool, now: &Current) {
        if now.list.is_some() {
            self.session.run(Command::ListLevel(if deeper { 1 } else { -1 }));
            return;
        }
        let step = Length::cm(1.25);
        let current = now.para.indent_start;
        let next = if deeper { (current + step).min(Length::cm(12.0)) } else { (current - step).max(Length::ZERO) };
        if next != current {
            self.paragraph_props(ParaProps { indent_start: Some(next), ..Default::default() });
        }
    }

    fn clipboard_action(&mut self, ctx: &egui::Context, action: &Action) -> bool {
        match action {
            Action::Copy => self.clipboard.copy(ctx, &self.session),
            Action::Cut => {
                if !self.session.range().is_caret() {
                    self.clipboard.copy(ctx, &self.session);
                    self.session.run(Command::Delete);
                    self.canvas.object = None;
                }
            }
            Action::Paste(pasted) => {
                self.clipboard.paste(&mut self.session, pasted, true);
            }
            Action::PastePlain(pasted) => {
                self.clipboard.paste(&mut self.session, pasted, false);
            }
            Action::PasteRequest => {
                if let Some(pasted) = self.clipboard.read() {
                    self.clipboard.paste(&mut self.session, &pasted, true);
                }
            }
            _ => return false,
        }
        true
    }

    fn view_action(&mut self, ctx: &egui::Context, action: &Action) -> bool {
        match action {
            Action::ZoomBy(k) => self.canvas.set_zoom(self.canvas.zoom * k),
            Action::ZoomTo(z) => self.canvas.set_zoom(*z),
            Action::FitWidth => self.canvas.fit_width = true,
            Action::ToggleMarks => self.canvas.show_marks = !self.canvas.show_marks,
            Action::ToggleSidebar => self.prefs.sidebar = !self.prefs.sidebar,
            Action::ToggleRuler => self.prefs.ruler = !self.prefs.ruler,
            Action::ToggleTheme => {
                let dark = ctx.theme() != egui::Theme::Dark;
                self.prefs.dark = Some(dark);
                ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            }
            Action::Language(lang) => {
                if self.session.path.is_none() && self.session.name == untitled(self.lang()) {
                    self.session.name = untitled(*lang);
                }
                self.prefs.language = lang.code().into();
            }
            Action::ShowComments => (self.prefs.sidebar, self.side_tab) = (true, sidebar::Tab::Properties),
            Action::OpenLink(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            _ => return false,
        }
        true
    }

    fn language_action(&mut self, action: &Action) -> bool {
        match action {
            Action::ReplaceWord(range, word) => {
                self.session.select(range.clone());
                self.session.run(Command::Insert(word.clone()));
            }
            Action::LearnWord(word, language) => {
                self.canvas.spelling.learn(word, language);
                self.prefs.personal.push((language.0.clone(), word.clone()));
            }
            Action::IgnoreWord(word, language) => self.canvas.spelling.ignore(word, language),
            Action::ToggleSpelling => {
                self.prefs.spelling = !self.prefs.spelling;
                self.canvas.spelling.enabled = self.prefs.spelling;
            }
            Action::ToggleAutocorrect => self.prefs.autocorrect = !self.prefs.autocorrect,
            Action::ToggleHyphenation => {
                let mut settings = self.session.doc().settings.clone();
                settings.hyphenate = !settings.hyphenate;
                self.session.run(Command::SetSettings(Box::new(settings)));
            }
            _ => return false,
        }
        true
    }

    /// Section holding the caret.
    fn section(&self) -> usize {
        let head = &self.session.range().head;
        match (head.story, head.path.first()) {
            (Story::Body, Some(Step::Block(i))) => self.session.doc().locate(*i).map_or(0, |(s, _)| s),
            (Story::Header { section, .. } | Story::Footer { section, .. }, _) => section,
            _ => 0,
        }
    }

    fn page_setup(&self) -> Option<(usize, rt_document::PageSetup)> {
        let section = self.section();
        Some((section, self.session.doc().sections.get(section)?.page.clone()))
    }

    /// A centred page number in the footer of the section; the caret stays where it was.
    fn page_numbers(&mut self) {
        let back = self.session.range().clone();
        let section = self.section();
        let field = Field { kind: FieldKind::PageNumber { format: None, offset: 0 }, result: "1".into() };
        let centred = ParaProps { alignment: Some(rt_document::Alignment::Center), ..Default::default() };
        self.session.grouped([
            Command::EditHeader { section, footer: true, variant: HeaderVariant::Default },
            Command::Paragraph(centred),
            Command::InsertField(field),
        ]);
        self.session.select(back);
    }

    fn structure(&mut self, action: &Action) -> bool {
        match action {
            Action::SectionBreak(start) => {
                self.session.run(Command::SectionBreak(*start));
            }
            Action::Columns(count) => {
                if let Some((section, mut setup)) = self.page_setup() {
                    (setup.columns.count, setup.columns.widths) = (*count, Vec::new());
                    self.session.run(Command::SetPageSetup { section, setup: Box::new(setup) });
                }
            }
            Action::PageNumbers => self.page_numbers(),
            Action::Margin { footer } => {
                if let Some(layout) = &self.canvas.layout {
                    zones::edit_margin(&mut self.session, layout, self.canvas.current_page, *footer);
                }
            }
            Action::Toc => {
                if !self.session.run(Command::InsertToc { levels: 3 }) {
                    self.no_headings = true;
                }
            }
            Action::UpdateToc => {
                self.session.run(Command::UpdateToc);
            }
            Action::ToggleTracking => {
                let on = !self.session.doc().settings.track_changes;
                self.session.run(Command::TrackChanges(on));
            }
            _ => return false,
        }
        true
    }

    fn open_dialog(&mut self, action: &Action) -> bool {
        self.dialog = Some(match action {
            Action::Link => {
                let url = crate::view::link_at(&self.session, &self.session.range().head).unwrap_or_default();
                Dialog::Link { url }
            }
            Action::Comment => {
                if self.session.range().is_caret() {
                    let head = self.session.range().head.clone();
                    self.session.select_word(&head);
                }
                Dialog::Comment { text: String::new() }
            }
            Action::PageSetup => Dialog::Page(Box::new(PageForm { setup: self.page_setup().map(|s| s.1).unwrap_or_default() })),
            Action::Properties => Dialog::Properties(Box::new(self.session.doc().meta.clone())),
            Action::ExportPdf => Dialog::Pdf(PdfForm { archive: false, bookmarks: true }),
            Action::Shortcuts => Dialog::Shortcuts,
            Action::Welcome => Dialog::Welcome,
            _ => return false,
        });
        true
    }

    pub fn perform(&mut self, ctx: &egui::Context, action: Action) {
        let version = self.session.version;
        if self.formatting(&action) || self.clipboard_action(ctx, &action) || self.language_action(&action) || self.structure(&action) {
            self.canvas.reveal |= version != self.session.version;
        } else if !self.view_action(ctx, &action) && !self.open_dialog(&action) {
            match action {
                Action::New => self.guard(ctx, Pending::New),
                Action::Open => self.guard(ctx, Pending::Open),
                Action::OpenRecent(path) => self.guard(ctx, Pending::OpenRecent(path)),
                Action::Template(template) => self.guard(ctx, Pending::Template(template)),
                Action::Close => self.guard(ctx, Pending::Close),
                Action::Quit => self.guard(ctx, Pending::Quit),
                Action::Save => self.save(ctx),
                Action::SaveAs => self.save_as(ctx),
                Action::Undo => {
                    self.canvas.object = None;
                    self.canvas.reveal |= self.session.undo();
                }
                Action::Redo => self.canvas.reveal |= self.session.redo(),
                Action::SelectAll => self.session.select_all(),
                // Outside tables, a page break is the start of a new paragraph on a new page: no empty line, and
                // the style chosen next leaves the text before alone.
                Action::Command(command) if *command == Command::PageBreak && self.session.range().head.path.len() == 1 => {
                    let start = ParaProps { page_break_before: Some(true), ..Default::default() };
                    self.canvas.reveal |= self.session.grouped([Command::Split, Command::Paragraph(start)]);
                }
                Action::Command(command) => self.canvas.reveal |= self.session.run(*command),
                Action::Picture => self.files.pick(ctx, true),
                Action::Find => self.open_find(),
                _ => {}
            }
        }
    }

    /// The selection in one paragraph, to start a search with.
    pub(crate) fn selected_word(&self) -> Option<String> {
        let range: &Range = self.session.range();
        (!range.is_caret() && range.anchor.path == range.head.path).then(|| self.session.selected_text())
    }
}
