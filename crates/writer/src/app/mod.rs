//! The application: its state and what each frame shows.

mod answers;
mod documents;
mod frame;
mod perform;

use crate::clipboard::Clipboard;
use crate::dialogs::{Dialog, Find, Pending};
use crate::files::Files;
use crate::i18n::Lang;
use crate::prefs::Prefs;
use crate::recovery::Recovery;
use crate::session::Session;
use crate::spelling::Speller;
use crate::view::Canvas;
use crate::worker::Worker;
use crate::{theme, ui};
use eframe::egui;
use rt_document::{Document, Range};
use std::path::PathBuf;

pub(crate) struct Toast {
    text: String,
    error: bool,
    until: f64,
}

pub struct App {
    pub session: Session,
    pub canvas: Canvas,
    pub prefs: Prefs,
    pub dialog: Option<Dialog>,
    pub find: Option<Find>,
    pub(crate) matches: Vec<Range>,
    pub(crate) toast: Option<Toast>,
    pub(crate) files: Files,
    pub(crate) clipboard: Clipboard,
    pub(crate) recovery: Recovery,
    pub(crate) families: Vec<String>,
    pub(crate) counter: crate::text::Counter,
    /// The reply being written to a comment.
    pub(crate) reply: Option<ui::Reply>,
    /// A table of contents was asked for and there is no heading.
    pub(crate) no_headings: bool,
    /// Headings of a version of the document.
    pub(crate) outline: (u64, Vec<crate::text::Heading>),
    /// The window title last sent.
    title: String,
    pub(crate) side_tab: ui::sidebar::Tab,
    /// What to do once the save in progress succeeds.
    pub(crate) after_save: Option<Pending>,
    pub(crate) allow_close: bool,
    /// Word and character counts of a version of the document.
    pub(crate) counts: (u64, (usize, usize)),
    /// Words selected, for a version and a selection.
    pub(crate) selected: (u64, Option<Range>, usize),
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) shots: Option<crate::shots::Shots>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) measure: Option<crate::measure::Measure>,
}

/// How the application is started.
#[derive(Default)]
pub struct Setup {
    /// File to open at once.
    pub open: Option<PathBuf>,
    /// Folder of the automatic copies; none turns them off.
    pub recovery: Option<PathBuf>,
    pub welcome: bool,
    /// Folder where to save the pictures of every screen, then quit.
    pub screenshots: Option<PathBuf>,
    /// Time of the start of the program, to measure it and quit.
    pub measure: Option<web_time::Instant>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, setup: Setup) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        theme::install_style(ctx);
        let prefs: Prefs = cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        ctx.options_mut(|o| {
            // Ctrl+plus and Ctrl+wheel zoom the pages, not the interface.
            o.zoom_with_keyboard = false;
            o.fallback_theme = egui::Theme::Light;
        });
        if let Some(dark) = prefs.dark {
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        }
        let lang = Lang::from_code(&prefs.language);
        let session = Session::new(Document::new(), untitled(lang));
        let mut spelling = Speller::default();
        spelling.enabled = prefs.spelling;
        for (language, word) in &prefs.personal {
            spelling.learn(word, &rt_core::Language(language.clone()));
        }
        let canvas = Canvas::new(Worker::new(ctx.clone()), spelling);
        let (recovery, mut found) = Recovery::open(setup.recovery);
        if cfg!(target_arch = "wasm32") {
            let kept = cc.storage.and_then(|s| s.get_string(crate::recovery::WEB_KEY));
            found.extend(kept.and_then(|text| crate::recovery::decode_text(&text)));
        }
        let dialog = if !found.is_empty() {
            Some(Dialog::Recover(found))
        } else {
            (setup.welcome && setup.open.is_none()).then_some(Dialog::Welcome)
        };
        let mut app = Self {
            session,
            canvas,
            prefs,
            dialog,
            find: None,
            matches: Vec::new(),
            toast: None,
            files: Files::default(),
            clipboard: Clipboard::default(),
            recovery,
            families: Vec::new(),
            counter: Default::default(),
            reply: None,
            no_headings: false,
            outline: (0, Vec::new()),
            title: String::new(),
            side_tab: Default::default(),
            after_save: None,
            allow_close: false,
            counts: (0, (0, 0)),
            selected: (0, None, 0),
            #[cfg(not(target_arch = "wasm32"))]
            shots: setup.screenshots.map(crate::shots::Shots::new),
            #[cfg(not(target_arch = "wasm32"))]
            measure: setup.measure.map(crate::measure::Measure::new),
        };
        if let Some(path) = setup.open {
            app.proceed(ctx, Pending::OpenRecent(path));
        }
        app
    }

    pub fn lang(&self) -> Lang {
        Lang::from_code(&self.prefs.language)
    }

    pub(crate) fn say(&mut self, ctx: &egui::Context, text: String, error: bool) {
        let until = ctx.input(|i| i.time) + if error { 7.0 } else { 3.0 };
        self.toast = Some(Toast { text, error, until });
    }
}

pub(crate) fn untitled(lang: Lang) -> String {
    lang.pick("Sans titre", "Untitled").to_owned()
}
