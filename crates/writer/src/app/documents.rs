//! Creating, opening, saving, exporting and closing.

use super::{App, untitled};
use crate::dialogs::{Dialog, PdfForm, Pending};
use crate::files::{self, Event};
use crate::session::Session;
use crate::templates::{self, Template};
use eframe::egui;
use rt_core::Length;
use rt_document::{Document, Media};
use rt_editor::Command;
use rt_files::Format;
use std::path::PathBuf;

impl App {
    /// Replaces the document.
    pub(crate) fn set_session(&mut self, session: Session) {
        self.session = session;
        self.canvas.reset();
        self.recovery.forget();
        (self.find, self.counts) = (None, (0, (0, 0)));
        (self.reply, self.outline) = (None, (0, Vec::new()));
        self.matches.clear();
    }

    fn new_document(&mut self, document: Document) {
        let name = untitled(self.lang());
        self.set_session(Session::new(document, name));
    }

    /// Does it at once, or asks first when work would be lost.
    pub(crate) fn guard(&mut self, ctx: &egui::Context, pending: Pending) {
        if self.session.dirty() {
            self.dialog = Some(Dialog::Unsaved(pending));
        } else {
            self.proceed(ctx, pending);
        }
    }

    pub(crate) fn proceed(&mut self, ctx: &egui::Context, pending: Pending) {
        self.dialog = None;
        match pending {
            Pending::New => self.new_document(Document::new()),
            Pending::Template(Template::Blank) => self.new_document(Document::new()),
            Pending::Template(template) => self.new_document(templates::build(template, self.lang())),
            Pending::Open => self.files.pick(ctx, false),
            Pending::OpenRecent(path) => match files::read_path(&path) {
                Ok(bytes) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.load(ctx, name, Some(path), &bytes);
                }
                Err(error) => {
                    self.prefs.recent.retain(|p| *p != path);
                    let text = format!("{} : {error}", self.lang().pick("Ouverture impossible", "Cannot open"));
                    self.say(ctx, text, true);
                }
            },
            Pending::OpenBytes(name, bytes) => self.load(ctx, name, None, &bytes),
            Pending::Close => {
                self.new_document(Document::new());
                self.dialog = Some(Dialog::Welcome);
            }
            Pending::Quit => {
                self.allow_close = true;
                self.recovery.forget();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    pub(crate) fn load(&mut self, ctx: &egui::Context, name: String, path: Option<PathBuf>, bytes: &[u8]) {
        match rt_files::open(bytes, &name) {
            Ok((document, format)) => {
                let (name, path, format) = savable(name, path, format);
                let mut session = Session::new(document, name);
                (session.format, session.path) = (format, path.clone());
                self.set_session(session);
                if let Some(path) = path {
                    self.prefs.remember(path);
                }
            }
            Err(error) => {
                let text = format!("{} « {name} » : {error}", self.lang().pick("Impossible d’ouvrir", "Cannot open"));
                self.say(ctx, text, true);
            }
        }
    }

    /// The bytes to write, or a message.
    fn serialize(&mut self, ctx: &egui::Context, format: Format, name: &str) -> Option<Vec<u8>> {
        match rt_files::save_as(self.session.doc(), format, name) {
            Ok(bytes) => Some(bytes),
            Err(error) => {
                self.after_save = None;
                let text = format!("{} : {error}", self.lang().pick("Enregistrement impossible", "Cannot save"));
                self.say(ctx, text, true);
                None
            }
        }
    }

    fn saved(&mut self, ctx: &egui::Context, path: Option<PathBuf>, format: Format, name: String) {
        self.session.mark_saved(self.session.version);
        self.recovery.forget();
        (self.session.format, self.session.name) = (format, name);
        if let Some(path) = path {
            self.prefs.remember(path.clone());
            self.session.path = Some(path);
        }
        let text = format!("{} : {}", self.lang().pick("Enregistré", "Saved"), self.session.name);
        self.say(ctx, text, false);
        if let Some(pending) = self.after_save.take() {
            self.proceed(ctx, pending);
        }
    }

    pub(crate) fn save(&mut self, ctx: &egui::Context) {
        let Some(path) = self.session.path.clone() else { return self.save_as(ctx) };
        let format = self.session.format;
        let Some(bytes) = self.serialize(ctx, format, &self.session.name.clone()) else { return };
        match files::write_path(&path, &bytes) {
            Ok(()) => {
                let name = self.session.name.clone();
                self.saved(ctx, Some(path), format, name);
            }
            Err(error) => {
                self.after_save = None;
                let text = format!("{} : {error}", self.lang().pick("Enregistrement impossible", "Cannot save"));
                self.say(ctx, text, true);
            }
        }
    }

    fn stem(&self) -> &str {
        self.session.name.rsplit_once('.').map_or(self.session.name.as_str(), |(stem, _)| stem)
    }

    pub(crate) fn save_as(&mut self, ctx: &egui::Context) {
        let suggested = format!("{}.docx", self.stem());
        self.files.save_target(ctx, &suggested, false);
    }

    pub(crate) fn choose_pdf_target(&mut self, ctx: &egui::Context, form: PdfForm) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("pdf"), (form.archive, form.bookmarks)));
        let suggested = format!("{}.pdf", self.stem());
        self.files.save_target(ctx, &suggested, true);
    }

    fn write_to(&mut self, ctx: &egui::Context, handle: rfd::FileHandle, export: bool) {
        let name = handle.file_name();
        let format = rt_files::Format::from_name(&name).unwrap_or(Format::Docx);
        let bytes = if export {
            let (archive, bookmarks) = ctx.data(|d| d.get_temp(egui::Id::unique("pdf"))).unwrap_or((false, true));
            match crate::engine::export_pdf(self.session.doc(), archive, bookmarks) {
                Ok(bytes) => bytes,
                Err(error) => {
                    let text = format!("{} : {error}", self.lang().pick("Export impossible", "Export failed"));
                    return self.say(ctx, text, true);
                }
            }
        } else {
            let Some(bytes) = self.serialize(ctx, format, &name) else { return };
            bytes
        };
        match self.files.write(ctx, handle, bytes) {
            Ok(_) if export => {
                let text = format!("{} : {name}", self.lang().pick("PDF exporté", "PDF exported"));
                self.say(ctx, text, false);
            }
            Ok(path) => self.saved(ctx, path, format, name),
            Err(error) => {
                self.after_save = None;
                self.say(ctx, error, true);
            }
        }
    }

    pub(crate) fn add_picture(&mut self, ctx: &egui::Context, name: &str, bytes: Vec<u8>) {
        match crate::picture::probe(&bytes) {
            Ok((mime, size)) => {
                // Its natural size, shrunk to the width of the text.
                let width = self.session.doc().sections.first().map_or(Length::cm(16.0), |s| s.page.text_width());
                let natural = (Length::px(f64::from(size.0.max(1))), Length::px(f64::from(size.1.max(1))));
                let factor = (width.0 as f64 / natural.0.0 as f64).min(1.0);
                let media = Box::new(Media { mime: mime.into(), bytes });
                let command = Command::InsertImage { media, width: natural.0.scale(factor), height: natural.1.scale(factor) };
                self.canvas.reveal |= self.session.run(command);
            }
            Err(error) => {
                let text = format!("{} ({name}) : {error}", self.lang().pick("Image illisible", "Cannot read the picture"));
                self.say(ctx, text, true);
            }
        }
    }

    pub(crate) fn file_events(&mut self, ctx: &egui::Context) {
        for event in self.files.poll() {
            match event {
                Event::Opened { name, path, bytes } => self.load(ctx, name, path, &bytes),
                Event::Picture { name, bytes } => self.add_picture(ctx, &name, bytes),
                Event::Dropped { name, bytes } => self.dropped(ctx, name, bytes),
                Event::Target { handle, export } => self.write_to(ctx, handle, export),
                Event::Failed(error) => {
                    self.after_save = None;
                    self.say(ctx, error, true);
                }
                Event::Cancelled => self.after_save = None,
            }
        }
    }

    /// Files dropped on the window: a picture is inserted, anything else is opened.
    pub(crate) fn dropped_files(&mut self, ctx: &egui::Context) {
        if let Some(file) = ctx.input(|i| i.raw.dropped_files.first().cloned()) {
            let name = file.path().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            self.files.receive_dropped(ctx, name, file);
        }
    }

    pub(crate) fn dropped(&mut self, ctx: &egui::Context, name: String, bytes: Vec<u8>) {
        if crate::picture::probe(&bytes).is_ok() {
            self.add_picture(ctx, &name, bytes);
        } else {
            self.guard(ctx, Pending::OpenBytes(name, bytes));
        }
    }
}

/// `.doc` and `.fodt` can only be read: saving then asks for a new name, in the nearest format.
fn savable(name: String, path: Option<PathBuf>, format: Format) -> (String, Option<PathBuf>, Format) {
    let target = match format {
        Format::Doc => Format::Docx,
        Format::Fodt => Format::Odt,
        _ => return (name, path, format),
    };
    let stem = name.rsplit_once('.').map_or(name.as_str(), |n| n.0);
    (format!("{stem}.{}", target.extension()), None, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_only_format_is_saved_under_a_new_name() {
        let old = savable("letter.doc".into(), Some("/a/letter.doc".into()), Format::Doc);
        assert_eq!(old, ("letter.docx".into(), None, Format::Docx));
        assert_eq!(savable("flat.fodt".into(), None, Format::Fodt).0, "flat.odt");
        let kept = savable("x.docm".into(), Some("/a/x.docm".into()), Format::Docx);
        assert_eq!(kept.1, Some("/a/x.docm".into()));
    }
}
