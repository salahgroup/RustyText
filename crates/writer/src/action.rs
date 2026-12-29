//! Everything a button, a menu or a shortcut can ask for.

use rt_core::Language;
use rt_document::{Alignment, Range, SectionStart, StyleId};
use rt_editor::{Command, ListKind};

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    New,
    Open,
    OpenRecent(std::path::PathBuf),
    Template(crate::templates::Template),
    Save,
    SaveAs,
    Close,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste(String),
    PastePlain(String),
    /// Paste asked from a button: the clipboard has to be read first.
    PasteRequest,
    SelectAll,
    Bold,
    Italic,
    Underline,
    Strike,
    Superscript,
    Subscript,
    ClearFormat,
    Font(String),
    Size(f64),
    Grow(f64),
    Color(Option<rt_core::Color>),
    Highlight(Option<rt_core::Color>),
    Align(Alignment),
    Spacing(f64),
    Style(StyleId),
    List(ListKind),
    Indent(bool),
    /// An editor command that needs nothing else.
    Command(Box<Command>),
    Picture,
    Find,
    Link,
    OpenLink(String),
    Comment,
    ShowComments,
    SectionBreak(SectionStart),
    Columns(u8),
    PageNumbers,
    Margin {
        footer: bool,
    },
    Toc,
    UpdateToc,
    ToggleTracking,
    ReplaceWord(Range, String),
    LearnWord(String, Language),
    IgnoreWord(String, Language),
    ToggleSpelling,
    ToggleAutocorrect,
    ToggleHyphenation,
    PageSetup,
    Properties,
    ExportPdf,
    Shortcuts,
    Welcome,
    ZoomBy(f32),
    ZoomTo(f32),
    FitWidth,
    ToggleMarks,
    ToggleSidebar,
    ToggleRuler,
    ToggleTheme,
    Language(crate::i18n::Lang),
}

impl From<Command> for Action {
    fn from(command: Command) -> Self {
        Self::Command(Box::new(command))
    }
}
