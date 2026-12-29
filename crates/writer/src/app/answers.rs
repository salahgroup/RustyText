//! What the dialogs and the search window answered.

use super::App;
use crate::dialogs::{Find, FindChange, Outcome};
use crate::{recovery, session::Session};
use eframe::egui;
use rt_document::Range;
use rt_editor::{Command, Query};

impl App {
    pub(crate) fn answered(&mut self, ctx: &egui::Context, outcome: Outcome) {
        match outcome {
            Outcome::Keep => return,
            Outcome::Cancel => self.after_save = None,
            Outcome::Act(action) => {
                self.dialog = None;
                return self.perform(ctx, action);
            }
            Outcome::Link(url) => {
                self.session.run(Command::InsertLink { url, title: String::new(), text: String::new() });
            }
            Outcome::Comment(body) => {
                self.session.run(Command::InsertComment(body));
                self.prefs.sidebar = true;
            }
            Outcome::Page(setup) => {
                if let Some(section) = self.dialog_section() {
                    self.session.run(Command::SetPageSetup { section, setup });
                }
            }
            Outcome::Properties(meta) => {
                self.session.run(Command::SetMetadata(meta));
            }
            Outcome::Pdf(form) => self.choose_pdf_target(ctx, form),
            Outcome::SaveThen(pending) => {
                self.dialog = None;
                self.after_save = Some(pending);
                return self.save(ctx);
            }
            Outcome::DiscardThen(pending) => return self.proceed(ctx, pending),
            Outcome::Recover(found, keep) => self.recover(ctx, found, keep),
        }
        self.dialog = None;
    }

    fn dialog_section(&self) -> Option<usize> {
        let head = &self.session.range().head;
        match (head.story, head.path.first()) {
            (rt_document::Story::Body, Some(rt_document::Step::Block(i))) => self.session.doc().locate(*i).map(|l| l.0),
            _ => Some(0),
        }
    }

    pub(crate) fn open_find(&mut self) {
        let mut find = self.find.take().unwrap_or_default();
        find.focus = true;
        if let Some(word) = self.selected_word() {
            find.needle = word;
        }
        self.find = Some(find);
        self.search(true);
    }

    fn select_match(&mut self, index: usize) {
        if let Some(found) = self.matches.get(index) {
            self.session.select(found.clone());
            self.canvas.reveal = true;
            if let Some(find) = &mut self.find {
                find.current = index + 1;
            }
        }
    }

    /// Searches again; `select` moves to the first match from the caret.
    fn search(&mut self, select: bool) {
        let Some(find) = &mut self.find else { return };
        let found = self.session.editor().find_all(&find.query());
        find.invalid = !find.needle.is_empty() && found.is_err();
        self.matches = found.unwrap_or_default();
        find.count = self.matches.len();
        find.current = find.current.min(find.count);
        let from = self.session.range().ordered().0.clone();
        let next = self.matches.iter().position(|m| m.anchor.compare(&from) != Some(std::cmp::Ordering::Less)).unwrap_or(0);
        if select {
            self.select_match(next);
        }
    }

    pub(crate) fn find_changed(&mut self, change: FindChange) {
        let Some(Find { current, replacement, .. }) = &self.find else { return };
        let (current, with) = (*current, replacement.clone());
        let query: Query = self.find.as_ref().map(Find::query).unwrap_or_default();
        match change {
            FindChange::Close => self.find = None,
            FindChange::Query => self.search(true),
            FindChange::Next | FindChange::Previous => {
                self.search(false);
                let n = self.matches.len().max(1);
                let step = if change == FindChange::Next { 1 } else { n - 1 };
                // Before any match is selected, "next" is the first one.
                self.select_match(if current == 0 { 0 } else { (current - 1 + step) % n });
            }
            FindChange::Replace => {
                self.session.run(Command::Replace { query, with });
                self.search(true);
                self.canvas.reveal = true;
            }
            FindChange::ReplaceAll => {
                self.session.run(Command::ReplaceAll { query, with });
                let head = self.session.range().head.clone();
                self.session.select(Range::caret(head));
                self.search(false);
            }
        }
    }

    fn recover(&mut self, ctx: &egui::Context, found: Vec<recovery::Found>, keep: bool) {
        // Only one document fits in the window: the others stay for next time.
        let mut found = found.into_iter();
        if !keep {
            return found.for_each(|f| recovery::delete(&f));
        }
        let Some(first) = found.next() else { return };
        let mut session = Session::new(first.snapshot.document.clone(), first.snapshot.name.clone());
        session.path = first.snapshot.path.clone();
        session.format = session.path.as_deref().and_then(|p| rt_files::Format::from_name(p.to_str()?)).unwrap_or(rt_files::Format::Docx);
        session.mark_unsaved();
        self.set_session(session);
        // Our own copy exists before the old one goes.
        self.recovery.write(self.session.version, &first.snapshot);
        recovery::delete(&first);
        let rest = found.count();
        if rest > 0 {
            let lang = self.lang();
            let text = format!("{rest} {}", lang.pick("autre(s) copie(s) proposée(s) au prochain démarrage", "more offered next time"));
            self.say(ctx, text, false);
        }
    }
}
