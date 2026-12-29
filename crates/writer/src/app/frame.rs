//! One frame: input, bars, document, dialogs.

use super::App;
use crate::action::Action;
use crate::dialogs::{self, Pending};
use crate::session::Session;
use crate::theme::palette;
use crate::ui::{Current, header, menus, ruler, sidebar, statusbar, toolbar};
use crate::{recovery, view};
use eframe::egui::{self, Align2, Frame, Margin, Panel, RichText, Ui, vec2};
use rt_core::Language;
use rt_document::{CharProps, Step, Story};
use rt_editor::Command;
use unicode_segmentation::UnicodeSegmentation;

/// Window width under which the side panel is left out.
const SIDE_FROM: f32 = 760.0;

impl App {
    fn keyboard(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            return;
        }
        let in_text = ctx.memory(|m| m.focused().is_none_or(|id| id == view::canvas_id()));
        for action in view::keyboard(ctx, &mut self.canvas, &mut self.session, in_text, self.prefs.autocorrect) {
            self.perform(ctx, action);
        }
    }

    fn close_request(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.session.dirty() && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Some(dialogs::Dialog::Unsaved(Pending::Quit));
        } else {
            self.recovery.forget();
        }
    }

    fn bars(&mut self, ui: &mut Ui) -> Vec<Action> {
        let ctx = ui.ctx().clone();
        let p = palette(&ctx);
        let lang = self.lang();
        let current = Current::read(&self.session);
        let bar = Frame::new().fill(p.chrome).inner_margin(Margin::symmetric(10, 6));
        let mut actions = Vec::new();
        Panel::top("header").frame(bar).show_separator_line(false).show(ui, |ui| {
            let title = header::Title { name: &self.session.name, dirty: self.session.dirty() };
            let roomy = ctx.content_rect().width() >= SIDE_FROM;
            let panel = roomy.then_some(self.prefs.sidebar);
            let switches = menus::Switches {
                spelling: self.prefs.spelling,
                autocorrect: self.prefs.autocorrect,
                hyphenation: self.session.doc().settings.hyphenate,
            };
            actions.extend(header::show(ui, title, &current, lang, panel, &switches));
        });
        Panel::top("toolbar").frame(bar).show(ui, |ui| {
            actions.extend(toolbar::show(ui, self.session.doc(), &current, &self.families, lang));
        });
        self.status_bar(ui, &mut actions);
        if self.prefs.sidebar && ctx.content_rect().width() >= SIDE_FROM {
            self.side_panel(ui, &current, &mut actions);
        }
        if self.prefs.ruler {
            self.ruler(ui, &current);
        }
        actions
    }

    fn status_bar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let p = palette(ui.ctx());
        let lang = self.lang();
        if self.counts.0 != self.session.version {
            self.counts = (self.session.version, self.counter.count(self.session.doc()));
        }
        // Copying the selection to count it is only worth it when it changes.
        let key = (self.session.version, Some(self.session.range().clone()));
        if (self.selected.0, &self.selected.1) != (key.0, &key.1) {
            let words = if self.session.range().is_caret() { 0 } else { self.session.selected_text().unicode_words().count() };
            self.selected = (key.0, key.1, words);
        }
        let selected = self.selected.2;
        let status = statusbar::Status {
            page: self.canvas.current_page + 1,
            pages: self.canvas.page_count(),
            words: self.counts.1.0,
            characters: self.counts.1.1,
            selected_words: selected,
            language: self.session.doc().settings.language.0.clone(),
            zoom: self.canvas.zoom,
        };
        let frame = Frame::new().fill(p.chrome).inner_margin(Margin::symmetric(14, 3));
        let mut changes = Vec::new();
        Panel::bottom("status").frame(frame).show(ui, |ui| changes = statusbar::show(ui, &status, lang));
        for change in changes {
            match change {
                statusbar::Change::Act(action) => actions.push(action),
                statusbar::Change::Language(tag) => self.set_language(tag),
            }
        }
    }

    /// The language of the selection, or of the document.
    fn set_language(&mut self, tag: &str) {
        let language = Language(tag.into());
        if self.session.range().is_caret() {
            let mut settings = self.session.doc().settings.clone();
            settings.language = language;
            self.session.run(Command::SetSettings(Box::new(settings)));
        } else {
            self.session.run(Command::Format(CharProps { language: Some(language), ..Default::default() }));
        }
    }

    fn side_panel(&mut self, ui: &mut Ui, current: &Current, actions: &mut Vec<Action>) {
        let p = palette(ui.ctx());
        let lang = self.lang();
        let frame = Frame::new().fill(p.chrome).inner_margin(Margin::symmetric(12, 6));
        let mut changes = Vec::new();
        Panel::right("side").frame(frame).default_size(268.0).size_range(230.0..=420.0).show(ui, |ui| {
            let state = sidebar::State { tab: &mut self.side_tab, reply: &mut self.reply, outline: &mut self.outline };
            changes = sidebar::show(ui, state, &self.session, current, lang);
        });
        for change in changes {
            match change {
                sidebar::Change::Act(action) => actions.push(action),
                sidebar::Change::Paragraph(props) => self.paragraph_props(*props),
                sidebar::Change::Jump(at) => self.canvas.jump = Some(at),
            }
        }
    }

    fn ruler(&mut self, ui: &mut Ui, current: &Current) {
        let p = palette(ui.ctx());
        let lang = self.lang();
        let Some(page) = self.canvas.page_span else { return };
        let section = match self.session.range().head.path.first() {
            Some(Step::Block(i)) if self.session.range().head.story == Story::Body => self.session.doc().locate(*i).map_or(0, |l| l.0),
            _ => 0,
        };
        let setup = self.session.doc().sections.get(section).map(|s| s.page.clone()).unwrap_or_default();
        let mut change = None;
        Panel::top("ruler").frame(Frame::new().fill(p.canvas)).show_separator_line(false).show(ui, |ui| {
            change = ruler::show(ui, &setup, &current.para, page, lang);
        });
        if let Some(props) = change {
            self.paragraph_props(props);
        }
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some(toast) = &self.toast else { return };
        if now > toast.until {
            self.toast = None;
            return;
        }
        let p = palette(ctx);
        let fade = ((toast.until - now) / 0.25).min(1.0) as f32;
        egui::Area::new(egui::Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -52.0)).interactable(false).show(ctx, |ui| {
            ui.set_opacity(fade);
            let stroke = if toast.error { p.danger } else { p.border };
            Frame::popup(ui.style()).stroke((1.0, stroke)).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                ui.set_max_width((ui.ctx().content_rect().width() - 80.0).min(520.0));
                ui.label(RichText::new(&toast.text).color(if toast.error { p.danger } else { p.text }));
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    fn autosave(&mut self, ctx: &egui::Context) {
        if !self.session.dirty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let session = &self.session;
        self.recovery.save(now, session.version, || snapshot(session));
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(recovery::EVERY));
    }

    fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.file_events(&ctx);
        self.dropped_files(&ctx);
        self.close_request(&ctx);
        self.keyboard(&ctx);
        let actions = self.bars(ui);
        for action in actions {
            self.perform(&ctx, action);
        }
        self.canvas.blocked = self.dialog.is_some();
        let top = ui.available_rect_before_wrap().top();
        let lang = self.lang();
        let central = egui::CentralPanel::default().frame(Frame::new());
        for action in central.show(ui, |ui| self.canvas.show(ui, &mut self.session, lang)).inner {
            self.perform(&ctx, action);
        }
        self.after_first_layout();
        if std::mem::take(&mut self.no_headings) {
            let text = lang.pick("Aucun titre : appliquez d’abord un style « Titre ».", "No heading: apply a “Heading” style first.");
            self.say(&ctx, text.to_owned(), false);
        }
        if let Some(change) = self.find.as_mut().and_then(|f| f.show(&ctx, lang, top + 8.0)) {
            self.find_changed(change);
        }
        if let Some(mut dialog) = self.dialog.take() {
            let outcome = dialogs::show(&ctx, &mut dialog, lang, &self.prefs.recent);
            self.dialog = Some(dialog);
            self.answered(&ctx, outcome);
        }
        self.toast(&ctx);
        self.autosave(&ctx);
        self.web_marks();
        let title = format!("{} — RustyText", self.session.name);
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// The list of fonts, once the layout thread has found them: asking earlier would wait for it.
    fn after_first_layout(&mut self) {
        if self.families.is_empty() && self.canvas.layout.is_some() {
            self.families = crate::engine::fonts().families();
        }
    }

    /// Tells the web page whether leaving it would lose work.
    fn web_marks(&self) {
        #[cfg(target_arch = "wasm32")]
        if let Some(body) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) {
            // Failing only loses the warning; the automatic copy remains.
            let _ = body.set_attribute("data-unsaved", if self.session.dirty() { "yes" } else { "no" });
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mut shots) = self.shots.take() {
            shots.tick(self, ui.ctx());
            self.shots = Some(shots);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mut measure) = self.measure.take() {
            measure.tick(self, ui.ctx());
            self.measure = Some(measure);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        if let Some(shots) = &mut self.shots {
            shots.input(input);
        }
        if let Some(measure) = &mut self.measure {
            measure.input(input);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.shots_running() {
            return;
        }
        eframe::set_value(storage, eframe::APP_KEY, &self.prefs);
        // In the browser the automatic copy lives in its storage. A copy still being offered is left alone.
        if cfg!(target_arch = "wasm32") && !matches!(self.dialog, Some(dialogs::Dialog::Recover(_))) {
            let copy = if self.session.dirty() { recovery::encode_text(&self.snapshot()) } else { String::new() };
            storage.set_string(recovery::WEB_KEY, copy);
        }
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f64(recovery::EVERY)
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.recovery.close();
    }
}

fn snapshot(session: &Session) -> recovery::Snapshot {
    recovery::Snapshot { name: session.name.clone(), path: session.path.clone(), document: session.doc().clone() }
}

impl App {
    fn snapshot(&self) -> recovery::Snapshot {
        snapshot(&self.session)
    }

    fn shots_running(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self.shots.is_some() || self.measure.is_some();
        #[cfg(target_arch = "wasm32")]
        false
    }
}
