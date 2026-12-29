//! Text document model: what a Writer document contains, independent of any file format and of the screen.
//!
//! A [`Document`] is cheap to clone: blocks, styles and media sit behind `Arc`. Undo keeps clones, and the layout
//! engine recognises an untouched block by pointer equality. Change a block through `Arc::make_mut`.

mod document;
mod drawing;
mod notes;
mod numbering;
mod page;
mod paragraph;
mod position;
mod props;
mod resolve;
mod style;
mod table;

pub use document::{Block, Document, Media, MediaId, Metadata, Settings};
pub use drawing::{
    Anchor, Crop, Drawing, DrawingKind, HorizontalAlign, HorizontalFrom, Shape, ShapeKind, VerticalAlign, VerticalFrom, Wrap,
};
pub use notes::{Comment, CommentId, Note, NoteId, NoteKind, NoteSettings, Restart, Revision, RevisionKind};
pub use numbering::{ListDef, ListId, ListLevel, ListRef, Marker, NumberFormat};
pub use page::{Columns, HeaderFooter, LineNumbering, Orientation, PageBorders, PageSetup, Section, SectionStart};
pub use paragraph::{Field, FieldKind, Inline, Mark, MarkKind, OBJECT, Paragraph, Run};
pub use position::{HeaderVariant, Path, Position, Range, Step, Story};
pub use props::{
    Alignment, Border, BorderStyle, Borders, CharProps, DropCap, LineSpacing, ParaProps, Shading, TabAlign, TabLeader, TabStop, Underline,
    UnderlineStyle, VerticalPosition,
};
pub use resolve::{CharFormat, ParaFormat};
pub use style::{Style, StyleId, StyleKind, StyleSheet};
pub use table::{Cell, CellMerge, CellVertical, Row, Table, TablePosition, TableProps, TableWidth};
