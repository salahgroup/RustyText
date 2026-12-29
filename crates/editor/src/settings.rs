//! Changes to the document as a whole: page setup, properties and settings.

use crate::{Editor, Op};
use rt_document::{Metadata, PageSetup, Settings};

impl Op<'_> {
    pub(crate) fn set_page_setup(&mut self, section: usize, setup: PageSetup) {
        let mut sections = self.tx.doc.sections.clone();
        let Some(target) = sections.get_mut(section) else { return };
        target.page = setup;
        self.tx.sections(sections);
    }

    pub(crate) fn set_metadata(&mut self, meta: Metadata) {
        self.tx.metadata(meta);
    }

    pub(crate) fn set_settings(&mut self, settings: Settings) {
        self.tx.settings(settings);
    }
}

impl Editor {
    /// Mark to give [`Editor::join_undo`] later.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// Makes one undo step of those added since `depth`, which later typing does not extend.
    pub fn join_undo(&mut self, depth: usize) {
        if self.undo.len() <= depth {
            return;
        }
        let mut later = self.undo.split_off(depth + 1);
        let Some(first) = self.undo.last_mut() else { return };
        for entry in &mut later {
            first.changes.append(&mut entry.changes);
        }
        if let Some(last) = later.pop() {
            first.after = last.after;
        }
        first.typing = None;
    }
}

#[cfg(test)]
mod tests {
    use crate::{Command, Editor};
    use rt_core::Length;
    use rt_document::{Document, Metadata};

    #[test]
    fn page_setup_and_properties_can_be_undone() {
        let mut e = Editor::new(Document::from_text("a"));
        let mut setup = e.document.sections[0].page.clone();
        setup.margins.left = Length::cm(4.0);
        assert!(e.run(Command::SetPageSetup { section: 0, setup: Box::new(setup) }));
        assert!(e.run(Command::SetMetadata(Box::new(Metadata { title: "T".into(), ..Metadata::default() }))));
        assert!(e.undo() && e.document.meta.title.is_empty());
        assert!(e.undo() && e.document.sections[0].page.margins.left == Length::cm(2.5));
    }

    #[test]
    fn joined_steps_undo_together() {
        let mut e = Editor::new(Document::new());
        let depth = e.undo_depth();
        e.run(Command::Insert("un".into()));
        e.run(Command::Split);
        e.run(Command::Insert("deux".into()));
        e.join_undo(depth);
        assert_eq!(e.undo_depth(), depth + 1);
        assert!(e.undo());
        assert_eq!(e.document.plain_text(), "");
        assert!(e.redo());
        assert_eq!(e.document.plain_text(), "un\ndeux");
    }
}
