//! Copy and paste, keeping the formatting when possible.

use crate::session::Session;
use crate::text;
use eframe::egui;
use rt_document::Document;
use rt_editor::Command;
use rt_textformats::clipboard as forms;

#[derive(Default)]
pub struct Clipboard {
    /// The last copy made here: it pastes back with nothing lost, even without a system clipboard.
    own: Option<(String, Document)>,
    #[cfg(not(target_arch = "wasm32"))]
    system: Option<arboard::Clipboard>,
}

/// Line endings differ between systems.
fn normal(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl Clipboard {
    #[cfg(not(target_arch = "wasm32"))]
    fn system(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.system.is_none() {
            self.system = arboard::Clipboard::new().ok();
        }
        self.system.as_mut()
    }

    pub fn copy(&mut self, ctx: &egui::Context, session: &Session) {
        let Some(fragment) = session.editor().copy() else { return };
        let offered = forms::copy(&fragment).unwrap_or_default();
        let plain = offered.text.unwrap_or_else(|| text::fragment_text(Some(fragment.clone())));
        self.own = Some((plain.clone(), fragment));
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(html) = &offered.html
            && self.system().is_some_and(|s| s.set_html(html.as_str(), Some(plain.as_str())).is_ok())
        {
            return;
        }
        ctx.copy_text(plain);
    }

    /// Text of the system clipboard, for the paste button.
    pub fn read(&mut self) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(found) = self.system().and_then(|s| s.get_text().ok()) {
            return Some(found);
        }
        self.own.as_ref().map(|(plain, _)| plain.clone())
    }

    fn rich(&mut self, pasted: &str) -> Option<Document> {
        if let Some((plain, fragment)) = &self.own
            && normal(plain) == pasted
        {
            return Some(fragment.clone());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let html = self.system()?.get().html().ok()?;
            forms::paste(&forms::Clipboard { rtf: None, html: Some(html), text: Some(pasted.to_owned()) }).ok()
        }
        #[cfg(target_arch = "wasm32")]
        None
    }

    pub fn paste(&mut self, session: &mut Session, pasted: &str, formatted: bool) -> bool {
        let pasted = normal(pasted);
        match formatted.then(|| self.rich(&pasted)).flatten() {
            Some(fragment) => session.run(Command::Paste(Box::new(fragment))),
            None if pasted.is_empty() => false,
            None => session.run(Command::Insert(pasted)),
        }
    }
}
