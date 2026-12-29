//! Spelling of the paragraphs on screen, checked away from the interface.

use crate::session::Session;
use eframe::egui;
use rt_core::{Language, Rect};
use rt_document::{Position, Range};
use rt_language::Dictionaries;
use rt_layout::Layout;
use std::collections::HashMap;
use std::ops::Range as Bytes;
use std::sync::{Arc, Mutex, PoisonError};
use unicode_segmentation::UnicodeSegmentation;

/// Checked paragraphs remembered.
const KEPT: usize = 4_000;

type Key = (Language, String);

/// A word of the text.
#[derive(Clone, PartialEq, Debug)]
pub struct Word {
    pub range: Range,
    pub text: String,
    pub language: Language,
    pub wrong: bool,
}

#[cfg(not(target_arch = "wasm32"))]
struct Checker {
    send: std::sync::mpsc::Sender<Key>,
    done: std::sync::mpsc::Receiver<(Key, Vec<Bytes<usize>>)>,
}

pub struct Speller {
    pub enabled: bool,
    dictionaries: Arc<Mutex<Dictionaries>>,
    /// `None` while the answer is awaited.
    known: HashMap<Key, Option<Vec<Bytes<usize>>>>,
    #[cfg(not(target_arch = "wasm32"))]
    checker: Option<Checker>,
}

impl Default for Speller {
    fn default() -> Self {
        Self {
            enabled: true,
            dictionaries: Arc::new(Mutex::new(Dictionaries::bundled())),
            known: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            checker: None,
        }
    }
}

impl Speller {
    fn dictionaries(&self) -> std::sync::MutexGuard<'_, Dictionaries> {
        self.dictionaries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn clear(&mut self) {
        self.known.clear();
    }

    /// Adds to the personal dictionary.
    pub fn learn(&mut self, word: &str, language: &Language) {
        self.dictionaries().add_word(word, language);
        self.clear();
    }

    pub fn ignore(&mut self, word: &str, language: &Language) {
        self.dictionaries().ignore(word, language);
        self.clear();
    }

    pub fn suggest(&self, word: &Word) -> Vec<String> {
        self.dictionaries().suggest(&word.text, &word.language)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ask(&mut self, ctx: &egui::Context, key: Key) {
        let checker = self.checker.get_or_insert_with(|| {
            let (send, inbox) = std::sync::mpsc::channel::<Key>();
            let (outbox, done) = std::sync::mpsc::channel();
            let (dictionaries, ctx) = (self.dictionaries.clone(), ctx.clone());
            // Without the thread nothing is underlined, which loses nothing.
            let _ = std::thread::Builder::new().name("speller".into()).spawn(move || {
                while let Ok((language, text)) = inbox.recv() {
                    let found = dictionaries.lock().unwrap_or_else(PoisonError::into_inner).check(&text, &language);
                    if outbox.send(((language, text), found)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
            Checker { send, done }
        });
        let _ = checker.send.send(key);
    }

    #[cfg(target_arch = "wasm32")]
    fn ask(&mut self, ctx: &egui::Context, key: Key) {
        let found = self.dictionaries().check(&key.1, &key.0);
        self.known.insert(key, Some(found));
        ctx.request_repaint();
    }

    fn receive(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(checker) = &self.checker {
            for (key, found) in checker.done.try_iter() {
                self.known.insert(key, Some(found));
            }
        }
    }

    fn key(session: &Session, at: &Position) -> Option<Key> {
        let doc = session.doc();
        let p = doc.paragraph(at)?;
        Some((doc.mark_format(p).language, p.text.clone()))
    }

    /// Areas to underline on the pages shown.
    pub fn marks(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        layout: &Layout,
        shown: impl Iterator<Item = usize>,
    ) -> Vec<(usize, Rect)> {
        let mut out = Vec::new();
        if !self.enabled {
            return out;
        }
        self.receive();
        if self.known.len() > KEPT {
            self.clear();
        }
        let caret = &session.range().head;
        // The web page checks as it draws: a few paragraphs per frame.
        let mut budget = if cfg!(target_arch = "wasm32") { 4 } else { usize::MAX };
        for page in shown {
            for area in layout.text_areas(page) {
                let at = Position { story: area.story, path: area.path, offset: 0 };
                let Some(key) = Self::key(session, &at) else { continue };
                let Some(found) = self.known.get(&key) else {
                    if budget > 0 && !key.1.is_empty() {
                        budget -= 1;
                        self.known.insert(key.clone(), None);
                        self.ask(ctx, key);
                    }
                    continue;
                };
                for word in found.iter().flatten() {
                    // The word being typed is not judged yet.
                    if caret.story == at.story && caret.path == at.path && caret.offset == word.end {
                        continue;
                    }
                    let range =
                        Range { anchor: Position { offset: word.start, ..at.clone() }, head: Position { offset: word.end, ..at.clone() } };
                    out.extend(layout.selection_on(&range, page).into_iter().map(|r| (page, r)));
                }
            }
        }
        out
    }

    /// The word holding a position, and whether it is misspelled.
    pub fn word_at(&self, session: &Session, at: &Position) -> Option<Word> {
        let (language, text) = Self::key(session, at)?;
        let wrong = self.dictionaries().check(&text, &language).into_iter().find(|w| w.start <= at.offset && at.offset <= w.end);
        let span = wrong
            .clone()
            .or_else(|| text.unicode_word_indices().map(|(i, w)| i..i + w.len()).find(|w| w.start <= at.offset && at.offset <= w.end))?;
        let position = |offset| Position { offset, ..at.clone() };
        Some(Word {
            text: text.get(span.clone())?.to_owned(),
            range: Range { anchor: position(span.start), head: position(span.end) },
            language,
            wrong: wrong.is_some(),
        })
    }
}
