//! `--screenshots DIR`: walks through the screens of the application, saves a picture of each and quits.

use crate::action::Action;
use crate::app::App;
use crate::dialogs::{Dialog, Outcome};
use crate::i18n::Lang;
use crate::session::Session;
use crate::templates::Template;
use eframe::egui::{self, Event, Pos2, pos2, vec2};
use rt_document::NoteKind;
use rt_editor::{Command, Motion};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Frames let through after the pages are ready, for animations to end.
const SETTLE: u32 = 14;

#[derive(Default)]
struct Step {
    name: &'static str,
    actions: Vec<Action>,
    /// Where the pointer rests, and clicks made on the way.
    pointer: Option<Pos2>,
    clicks: Vec<Pos2>,
    size: Option<(f32, f32)>,
    typed: &'static str,
    /// A right click, to open the context menu.
    menu: Option<Pos2>,
    /// Anything no [`Action`] can do.
    run: Option<fn(&mut App, &egui::Context)>,
}

pub struct Shots {
    folder: PathBuf,
    steps: std::vec::IntoIter<Step>,
    step: Option<Step>,
    frames: u32,
    waiting: bool,
    sender: Sender<Arc<egui::ColorImage>>,
    receiver: Receiver<Arc<egui::ColorImage>>,
}

fn shot(name: &'static str, actions: Vec<Action>) -> Step {
    Step { name, actions, ..Step::default() }
}

/// Puts a footnote, a link, highlighting, a picture, a table and a comment in one document.
fn insert_everything(app: &mut App, ctx: &egui::Context) {
    app.session.mark_saved(app.session.version);
    let mut signed = rt_document::Document::new();
    signed.meta.author = "Camille Martin".into();
    app.set_session(Session::new(signed, "Essai".into()));
    let say = |app: &mut App, text: &str| app.session.run(Command::Insert(text.into()));
    say(app, "Les objectifs du trimestre sont atteints");
    let back = app.session.range().clone();
    app.session.run(Command::InsertNote(NoteKind::Footnote));
    say(app, "Source : tableau de bord interne.");
    app.session.caret_at(back.head);
    app.session.move_to(Motion::ParagraphEnd, false);
    say(app, ". Voir aussi ");
    app.answered(ctx, Outcome::Link("https://example.org/bilan".into()));
    app.session.run(Command::Split);
    app.perform(ctx, Action::Highlight(Some(rt_core::Color::rgb(0xff, 0xf2, 0xa8))));
    say(app, "Point important à retenir.");
    app.perform(ctx, Action::Highlight(None));
    app.session.run(Command::Split);
    let gradient = image::RgbaImage::from_fn(360, 140, |x, y| image::Rgba([(x * 255 / 360) as u8, 120, 255 - (y * 255 / 140) as u8, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    if gradient.write_to(&mut png, image::ImageFormat::Png).is_ok() {
        app.add_picture(ctx, "dégradé.png", png.into_inner());
    }
    app.session.run(Command::Split);
    app.session.run(Command::InsertTable { rows: 3, columns: 4 });
    say(app, "Cellule");
    let at = |offset| rt_document::Position::body(0, offset);
    app.session.select(rt_document::Range { anchor: at(4), head: at(13) });
    app.answered(ctx, Outcome::Comment("Chiffres à vérifier avant envoi.".into()));
    app.side_tab = crate::ui::sidebar::Tab::Properties;
}

fn recent_documents(app: &mut App, _: &egui::Context) {
    app.prefs.recent =
        ["/home/camille/Documents/Rapport annuel.odt", "/home/camille/Documents/Lettre au syndic.docx"].map(PathBuf::from).to_vec();
}

fn recovered_work(app: &mut App, _: &egui::Context) {
    let snapshot = crate::recovery::Snapshot { name: "Compte rendu.docx".into(), path: None, document: app.session.doc().clone() };
    app.dialog = Some(Dialog::Recover(vec![crate::recovery::Found { file: PathBuf::new(), snapshot }]));
}

/// A short text with mistakes, to underline and correct.
fn mistakes(app: &mut App, _: &egui::Context) {
    app.session.mark_saved(app.session.version);
    let text = "Les résultats sont tres encourageants pour l'entreprize.\nNous continuron nos efforts.";
    app.set_session(Session::new(rt_document::Document::from_text(text), "Essai".into()));
}

/// Page numbers, then the caret in the header with a title.
fn header(app: &mut App, ctx: &egui::Context) {
    app.session.mark_saved(app.session.version);
    app.set_session(Session::new(crate::templates::build(Template::Report, app.lang()), "Rapport".into()));
    app.perform(ctx, Action::PageNumbers);
    app.session.run(Command::EditHeader { section: 0, footer: false, variant: rt_document::HeaderVariant::Default });
    app.session.run(Command::Insert("Rapport annuel 2026".into()));
}

/// Tracked insertions and deletions, two columns and a table of contents.
fn review(app: &mut App, ctx: &egui::Context) {
    app.session.mark_saved(app.session.version);
    app.set_session(Session::new(crate::templates::build(Template::Report, app.lang()), "Rapport".into()));
    app.session.move_to(Motion::Start, false);
    app.perform(ctx, Action::Toc);
    app.perform(ctx, Action::ToggleTracking);
    app.session.move_to(Motion::End, false);
    app.session.run(Command::Insert(" Ajout relu par la direction.".into()));
    for _ in 0..4 {
        app.session.run(Command::DeleteWordBack);
    }
    app.session.run(Command::Insert(" le comité.".into()));
    // Deleting text that was there before leaves it struck through.
    app.session.move_to(Motion::PreviousParagraph, false);
    app.session.move_to(Motion::PreviousParagraph, false);
    for _ in 0..3 {
        app.session.move_to(Motion::NextWord, true);
    }
    app.session.run(Command::Delete);
}

fn script() -> Vec<Step> {
    let report = Action::Template(Template::Report);
    vec![
        shot("01-welcome", vec![Action::Welcome]),
        shot("02-report", vec![report]),
        Step { pointer: Some(pos2(403.0, 62.0)), ..shot("03-hover", vec![]) },
        Step { clicks: vec![pos2(80.0, 62.0)], ..shot("04-styles-menu", vec![]) },
        shot("05-selection", vec![Action::SelectAll]),
        shot("06-dark", vec![Action::ToggleTheme]),
        Step { run: Some(recent_documents), ..shot("07-dark-welcome", vec![Action::Welcome]) },
        Step { typed: "a", ..shot("08-find", vec![Action::ToggleTheme, Action::Find]) },
        shot("09-page-setup", vec![Action::PageSetup]),
        shot("10-export", vec![Action::ExportPdf]),
        shot("11-properties", vec![Action::Properties]),
        shot("12-shortcuts", vec![Action::Shortcuts]),
        shot("13-unsaved", vec![Action::New]),
        shot("14-english", vec![Action::Language(Lang::En)]),
        Step { size: Some((660.0, 520.0)), ..shot("15-small", vec![Action::Language(Lang::Fr)]) },
        Step { size: Some((1280.0, 800.0)), ..shot("16-zoom", vec![Action::ZoomTo(2.5)]) },
        shot("17-width", vec![Action::FitWidth]),
        shot("18-page", vec![Action::ZoomTo(1.0), Action::Template(Template::Report)]),
        Step { clicks: vec![pos2(95.0, 20.0)], ..shot("19-file-menu", vec![]) },
        Step { clicks: vec![pos2(531.0, 62.0)], pointer: Some(pos2(60.0, 180.0)), ..shot("20-colours", vec![]) },
        Step { clicks: vec![pos2(916.0, 62.0)], pointer: Some(pos2(965.0, 135.0)), ..shot("21-table-grid", vec![]) },
        Step { clicks: vec![pos2(1227.0, 104.0)], ..shot("22-outline", vec![]) },
        Step { clicks: vec![pos2(1146.0, 104.0)], ..shot("23-styles", vec![]) },
        Step { typed: "Chiffres à vérifier avant envoi.", ..shot("24-comment", vec![Action::Comment]) },
        shot("25-link", vec![Action::Link]),
        shot("26-letter", vec![Action::Template(Template::Letter)]),
        Step { run: Some(insert_everything), ..shot("27-insertions", vec![]) },
        Step { run: Some(recovered_work), ..shot("29-recover", vec![]) },
        Step { clicks: vec![pos2(196.0, 20.0)], ..shot("30-insert-menu", vec![]) },
        Step { clicks: vec![pos2(297.0, 20.0)], ..shot("31-review-menu", vec![]) },
        Step { run: Some(header), ..shot("32-header", vec![]) },
        Step { run: Some(mistakes), ..shot("33-spelling", vec![]) },
        Step { menu: Some(pos2(270.0, 270.0)), ..shot("34-spelling-menu", vec![]) },
        Step { run: Some(insert_everything), menu: Some(pos2(250.0, 500.0)), ..shot("35-table-menu", vec![]) },
        Step { clicks: vec![pos2(380.0, 360.0)], ..shot("36-picture", vec![]) },
        Step { run: Some(review), ..shot("37-review", vec![]) },
    ]
}

impl Shots {
    pub fn new(folder: PathBuf) -> Self {
        let (sender, receiver) = channel();
        Self { folder, steps: script().into_iter(), step: None, frames: 0, waiting: false, sender, receiver }
    }

    pub fn input(&mut self, input: &mut egui::RawInput) {
        // A run must not depend on where the real pointer is.
        input.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone));
        let Some(step) = &self.step else { return };
        let button =
            |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let click = (self.frames / 3).checked_sub(1).and_then(|i| step.clicks.get(i as usize));
        match (click, self.frames % 3) {
            (Some(&at), 0) => input.events.push(Event::PointerMoved(at)),
            (Some(&at), 1) => input.events.push(button(at, true)),
            (Some(&at), _) => input.events.push(button(at, false)),
            (None, _) => {
                if let Some(at) = step.pointer {
                    input.events.push(Event::PointerMoved(at));
                }
            }
        }
        if let Some(at) = step.menu {
            let pressed =
                |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() };
            match self.frames {
                6 => input.events.push(Event::PointerMoved(at)),
                7 => input.events.push(pressed(true)),
                8 => input.events.push(pressed(false)),
                _ => {}
            }
        }
        if self.frames == 4 && !step.typed.is_empty() {
            input.events.push(Event::Text(step.typed.into()));
        }
    }

    fn save(&self, name: &str, image: &egui::ColorImage) {
        let [width, height] = image.resolution();
        let bytes: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
        let path = self.folder.join(format!("{name}.png"));
        let saved = std::fs::create_dir_all(&self.folder)
            .map_err(|e| e.to_string())
            .and_then(|()| image::RgbaImage::from_raw(width as u32, height as u32, bytes).ok_or_else(|| "bad size".to_owned()))
            .and_then(|picture| picture.save(&path).map_err(|e| e.to_string()));
        match saved {
            Ok(()) => println!("{}", path.display()),
            Err(error) => eprintln!("{}: {error}", path.display()),
        }
    }

    pub fn tick(&mut self, app: &mut App, ctx: &egui::Context) {
        ctx.request_repaint();
        if let Ok(image) = self.receiver.try_recv() {
            if let Some(step) = self.step.take() {
                self.save(step.name, &image);
            }
            self.waiting = false;
        }
        if self.waiting {
            return;
        }
        let Some(step) = &self.step else {
            self.step = self.steps.next();
            self.frames = 0;
            let Some(step) = &self.step else {
                // Unsaved work of the script is not worth a question.
                app.allow_close = true;
                return ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            };
            app.dialog = None;
            app.find = None;
            app.toast = None;
            egui::Popup::close_all(ctx);
            if let Some((w, h)) = step.size {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(w, h)));
            }
            for action in step.actions.clone() {
                // The script makes edits of its own; asking about them belongs only to its own step.
                if matches!(action, Action::Template(_)) {
                    app.session.mark_saved(app.session.version);
                }
                app.perform(ctx, action);
            }
            if let Some(run) = step.run {
                run(app, ctx);
            }
            if step.name == "13-unsaved" && app.dialog.is_none() {
                app.session.mark_unsaved();
                app.perform(ctx, Action::New);
            }
            return;
        };
        self.frames += 1;
        let clicks = 3 * (step.clicks.len() as u32 + 1);
        if self.frames > clicks + SETTLE && app.canvas.idle(&app.session) {
            let sender = self.sender.clone();
            let repaint = ctx.clone();
            let callback = egui::ScreenshotCallback::new(move |image| {
                if sender.send(image).is_ok() {
                    repaint.request_repaint();
                }
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(callback));
            self.waiting = true;
        }
    }
}
