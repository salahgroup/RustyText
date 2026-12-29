//! The list of commands and where each one goes.

use crate::{Op, Query};
use rt_core::{Length, NodeId};
use rt_document::{
    Borders, CharProps, CommentId, Document, Drawing, Field, HeaderVariant, Media, Metadata, NoteKind, PageSetup, ParaProps, Position,
    SectionStart, Settings, Shading, Style, StyleId,
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ListKind {
    Bullets,
    Numbers,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Case {
    Upper,
    Lower,
    /// First letter of each word.
    Title,
    /// First letter of each sentence.
    Sentence,
    Toggle,
}

/// Formatting picked up by the format painter.
#[derive(Clone, PartialEq, Debug)]
pub struct FormatClip {
    pub char_style: Option<StyleId>,
    pub char: CharProps,
    /// Paragraph style and direct formatting, when picked from a bare caret or a whole paragraph.
    pub para: Option<(StyleId, ParaProps)>,
}

#[derive(Clone, PartialEq, Debug)]
#[non_exhaustive]
pub enum Command {
    Insert(String),
    /// Enter: new paragraph.
    Split,
    Backspace,
    Delete,
    DeleteWordBack,
    DeleteWordForward,
    LineBreak,
    PageBreak,
    ColumnBreak,
    SectionBreak(SectionStart),
    /// Tab key: next cell, deeper list level or a tab character.
    Tab,
    /// Shift+Tab.
    BackTab,
    Paste(Box<Document>),
    /// Drag and drop of the selection.
    MoveSelection {
        to: Position,
        copy: bool,
    },
    Format(CharProps),
    Paragraph(ParaProps),
    Style(StyleId),
    /// Adds a style, or replaces the one with this id.
    DefineStyle {
        id: StyleId,
        style: Box<Style>,
    },
    /// Gives a style the formatting found at the caret.
    UpdateStyle(StyleId),
    ClearFormatting,
    ApplyFormat(Box<FormatClip>),
    ChangeCase(Case),
    ToggleList(ListKind),
    /// Moves list items by this many levels.
    ListLevel(i8),
    /// Starts counting again at this value from the current paragraph; `None` removes the restart.
    RestartList(Option<u32>),
    /// Joins the current list to the one before it.
    ContinueList,
    /// Paper, margins, columns, headers and numbering of a section.
    SetPageSetup {
        section: usize,
        setup: Box<PageSetup>,
    },
    SetMetadata(Box<Metadata>),
    SetSettings(Box<Settings>),
    InsertTable {
        rows: usize,
        columns: usize,
    },
    InsertRow {
        below: bool,
    },
    InsertColumn {
        after: bool,
    },
    DeleteRows,
    DeleteColumns,
    DeleteTable,
    MergeCells,
    SplitCell {
        rows: u16,
        columns: u16,
    },
    SortTable {
        column: usize,
        descending: bool,
        /// Leaves the first row where it is.
        header: bool,
    },
    ColumnWidth {
        column: usize,
        width: Length,
    },
    CellBorders(Borders),
    CellShading(Option<Shading>),
    InsertImage {
        media: Box<Media>,
        width: Length,
        height: Length,
    },
    /// A frame, shape or group; it gets new ids.
    InsertDrawing(Box<Drawing>),
    /// Replaces the drawing that has the same id.
    ChangeDrawing(Box<Drawing>),
    DeleteDrawing(NodeId),
    /// Adds a note and moves the caret into it.
    InsertNote(NoteKind),
    /// Comments the selection.
    InsertComment(String),
    ReplyComment {
        to: CommentId,
        text: String,
    },
    ResolveComment {
        id: CommentId,
        resolved: bool,
    },
    DeleteComment(CommentId),
    /// Links the selection, or inserts `text` (the URL when empty) as a link.
    InsertLink {
        url: String,
        title: String,
        text: String,
    },
    RemoveLink,
    InsertBookmark(String),
    DeleteBookmark(String),
    InsertField(Field),
    /// Creates the header or footer if needed and moves the caret into it.
    EditHeader {
        section: usize,
        footer: bool,
        variant: HeaderVariant,
    },
    RemoveHeader {
        section: usize,
        footer: bool,
        variant: HeaderVariant,
    },
    /// Table of contents from the headings down to this level.
    InsertToc {
        levels: u8,
    },
    UpdateToc,
    /// Replaces the selection if it is a match, then selects the next one.
    Replace {
        query: Query,
        with: String,
    },
    ReplaceAll {
        query: Query,
        with: String,
    },
    TrackChanges(bool),
    /// In the selection, or everywhere when `all`.
    AcceptChanges {
        all: bool,
    },
    RejectChanges {
        all: bool,
    },
}

impl Command {
    /// Carries content made outside this editor.
    pub(crate) fn brings_content(&self) -> bool {
        matches!(self, Self::Paste(_) | Self::InsertDrawing(_) | Self::ChangeDrawing(_) | Self::InsertField(_))
    }

    /// One visible character typed, which undo may group with its neighbours.
    pub(crate) fn is_typing(&self) -> bool {
        matches!(self, Self::Insert(t) if t.len() <= 64 && !t.chars().any(char::is_control) && t.graphemes(true).count() == 1)
    }
}

impl Op<'_> {
    pub(crate) fn dispatch(&mut self, command: Command) {
        use Command as C;
        match command {
            C::Insert(text) => self.insert(&text),
            C::Split => self.enter(),
            C::Backspace => self.backspace(false),
            C::DeleteWordBack => self.backspace(true),
            C::Delete => self.delete_forward(false),
            C::DeleteWordForward => self.delete_forward(true),
            C::LineBreak => self.insert_plain("\u{2028}"),
            C::PageBreak => self.insert_break(rt_document::Inline::PageBreak),
            C::ColumnBreak => self.insert_break(rt_document::Inline::ColumnBreak),
            C::SectionBreak(start) => self.section_break(start),
            C::Tab => self.tab(false),
            C::BackTab => self.tab(true),
            C::Paste(document) => self.paste(&document),
            C::MoveSelection { to, copy } => self.move_selection(&to, copy),
            C::Format(props) => self.format(&props),
            C::Paragraph(props) => self.paragraph_format(&props),
            C::Style(id) => self.apply_style(&id),
            C::DefineStyle { id, style } => self.define_style(id, *style),
            C::UpdateStyle(id) => self.update_style(&id),
            C::ClearFormatting => self.clear_formatting(),
            C::ApplyFormat(clip) => self.apply_format(&clip),
            C::ChangeCase(case) => self.change_case(case),
            C::ToggleList(kind) => self.toggle_list(kind),
            C::ListLevel(by) => self.list_level(by),
            C::RestartList(at) => self.restart_list(at),
            C::ContinueList => self.continue_list(),
            C::SetPageSetup { section, setup } => self.set_page_setup(section, *setup),
            C::SetMetadata(meta) => self.set_metadata(*meta),
            C::SetSettings(settings) => self.set_settings(*settings),
            C::InsertTable { rows, columns } => self.insert_table(rows, columns),
            C::InsertRow { below } => self.insert_row(below),
            C::InsertColumn { after } => self.insert_column(after),
            C::DeleteRows => self.delete_rows(),
            C::DeleteColumns => self.delete_columns(),
            C::DeleteTable => self.delete_table(),
            C::MergeCells => self.merge_cells(),
            C::SplitCell { rows, columns } => self.split_cell(rows, columns),
            C::SortTable { column, descending, header } => self.sort_table(column, descending, header),
            C::ColumnWidth { column, width } => self.column_width(column, width),
            C::CellBorders(borders) => self.each_cell(&mut |c| c.borders = borders),
            C::CellShading(shading) => self.each_cell(&mut |c| c.shading = shading),
            C::InsertImage { media, width, height } => self.insert_image(*media, width, height),
            C::InsertDrawing(drawing) => self.insert_drawing(*drawing),
            C::ChangeDrawing(drawing) => self.change_drawing(*drawing),
            C::DeleteDrawing(id) => self.delete_drawing(id),
            C::InsertNote(kind) => self.insert_note(kind),
            C::InsertComment(text) => self.insert_comment(&text),
            C::ReplyComment { to, text } => self.reply_comment(to, &text),
            C::ResolveComment { id, resolved } => self.resolve_comment(id, resolved),
            C::DeleteComment(id) => self.delete_comment(id),
            C::InsertLink { url, title, text } => self.insert_link(url, title, &text),
            C::RemoveLink => self.remove_link(),
            C::InsertBookmark(name) => self.insert_bookmark(&name),
            C::DeleteBookmark(name) => self.delete_bookmark(&name),
            C::InsertField(field) => self.insert_break(rt_document::Inline::Field(field)),
            C::EditHeader { section, footer, variant } => self.edit_header(section, footer, variant),
            C::RemoveHeader { section, footer, variant } => self.remove_header(section, footer, variant),
            C::InsertToc { levels } => self.insert_toc(levels),
            C::UpdateToc => self.update_toc(),
            C::Replace { query, with } => self.replace(&query, &with),
            C::ReplaceAll { query, with } => self.replace_all(&query, &with),
            C::TrackChanges(on) => self.track_changes(on),
            C::AcceptChanges { all } => self.review(all, true),
            C::RejectChanges { all } => self.review(all, false),
        }
    }
}
