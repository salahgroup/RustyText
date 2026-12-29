//! Reads groups and control words into a document.

mod control;
mod flow;

use super::header::Header;
use super::lexer::{Lexer, Token};
use super::objects::{Field, Picture};
use super::props::{Chr, Par};
use super::styles::{Entry, Styles};
use super::tables::{RowDef, Story};
use super::{MAX_GROUPS, codepage};
use crate::build::{self, MAX_BLOCKS};
use rt_core::{Color, Error, Length, Result, Size};
use rt_document::{Document, PageSetup, Section};

/// Longest name, instruction or property kept.
const MAX_BUFFER: usize = 1 << 16;

/// Where the text of the current group goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Dest {
    #[default]
    Text,
    Skip,
    FontTable,
    ColorTable,
    StyleSheet,
    ListTable,
    LevelText,
    OverrideTable,
    RevisionTable,
    Info,
    Picture,
    Instruction,
    BookmarkStart,
    BookmarkEnd,
    Shape,
    ShapeName,
    ShapeValue,
    OldList,
    Author,
    Date,
    RangeStart,
    RangeEnd,
}

/// What to do when the group closes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Opened {
    Note { endnote: bool },
    HeaderFooter { footer: bool, which: u8 },
    Comment,
    Picture,
    Field,
    Buffer,
    OldList,
}

#[derive(Clone, Default)]
pub(super) struct State {
    pub dest: Dest,
    pub opened: Option<Opened>,
    pub chr: Chr,
    pub par: Par,
    /// Characters that follow a `\u` and repeat it.
    pub uc: u8,
}

pub(super) struct Reader {
    pub doc: Document,
    pub header: Header,
    pub styles: Styles,
    pub entries: Vec<Entry>,
    pub state: State,
    stack: Vec<State>,
    pub stories: Vec<Story>,
    /// Bytes waiting to be decoded together.
    bytes: Vec<u8>,
    pub page: u16,
    skip: u8,
    surrogate: Option<u16>,
    pub buffer: String,
    pub pictures: Vec<Picture>,
    pub fields: Vec<Field>,
    /// Rows of the outer table and of a nested one.
    pub rows: [RowDef; 2],
    pub nested_row: bool,
    pub nest_level: usize,
    pub default_font: i32,
    pub font: i32,
    pub rgb: [Option<u8>; 3],
    pub setup: PageSetup,
    /// The section being read, then those already ended.
    pub section: Section,
    pub sections: Vec<Section>,
    pub paragraphs: usize,
    /// Set by `\*`: an unknown destination is skipped.
    ignorable: bool,
    pub shape_name: String,
    pub list_level_open: bool,
    pub comment_author: String,
    pub comment_initials: String,
    pub ranges: std::collections::HashMap<String, (usize, usize)>,
    pub comment_range: Option<String>,
    pub drop_space: bool,
}

/// Page of a file that says nothing about it.
fn letter() -> PageSetup {
    let inch = |v| Length::inches(v);
    PageSetup {
        size: Size::new(inch(8.5), inch(11.0)),
        margins: rt_core::Insets { top: inch(1.0), right: inch(1.25), bottom: inch(1.0), left: inch(1.25) },
        header_distance: inch(0.5),
        footer_distance: inch(0.5),
        ..PageSetup::default()
    }
}

/// Reads an RTF file or clipboard content.
pub fn read(bytes: &[u8]) -> Result<Document> {
    build::check_size(bytes)?;
    if !bytes.starts_with(b"{\\rtf") {
        return Err(Error::invalid("rtf", "not an RTF file"));
    }
    let mut reader = Reader::new();
    let mut lexer = Lexer::new(bytes);
    for token in &mut lexer {
        if !reader.token(token)? {
            break;
        }
        if reader.paragraphs > MAX_BLOCKS {
            return Err(Error::TooLarge("too many paragraphs".into()));
        }
    }
    reader.finish()
}

impl Reader {
    fn new() -> Self {
        let section = Section { page: letter(), ..Section::default() };
        let mut doc = Document::new();
        let sheet = std::sync::Arc::make_mut(&mut doc.styles);
        sheet.default_para = Default::default();
        sheet.default_char = super::styles::defaults("Times New Roman".into());
        Self {
            doc,
            header: Header::default(),
            styles: Styles::default(),
            entries: Vec::new(),
            state: State { uc: 1, ..State::default() },
            stack: Vec::new(),
            stories: vec![Story::default()],
            bytes: Vec::new(),
            page: 1252,
            skip: 0,
            surrogate: None,
            buffer: String::new(),
            pictures: Vec::new(),
            fields: Vec::new(),
            rows: Default::default(),
            nested_row: false,
            nest_level: 2,
            default_font: 0,
            font: 0,
            rgb: [None; 3],
            setup: letter(),
            section,
            sections: Vec::new(),
            paragraphs: 0,
            ignorable: false,
            shape_name: String::new(),
            list_level_open: false,
            comment_author: String::new(),
            comment_initials: String::new(),
            ranges: Default::default(),
            comment_range: None,
            drop_space: false,
        }
    }

    /// False once the outermost group is closed.
    fn token(&mut self, token: Token<'_>) -> Result<bool> {
        match token {
            Token::Open => {
                self.flush_bytes();
                if self.stack.len() >= MAX_GROUPS {
                    return Err(Error::TooLarge("RTF groups nested too deeply".into()));
                }
                self.skip = 0;
                self.stack.push(self.state.clone());
                self.state.opened = None;
            }
            Token::Close => {
                self.flush_bytes();
                self.skip = 0;
                self.ignorable = false;
                let Some(parent) = self.stack.pop() else { return Ok(false) };
                self.close(&parent);
                self.state = parent_with_pn(parent, &self.state);
                return Ok(!self.stack.is_empty());
            }
            Token::Word(word, number) => {
                self.flush_bytes();
                if self.skip > 0 {
                    self.skip -= 1;
                } else {
                    let ignorable = std::mem::take(&mut self.ignorable);
                    if self.state.dest != Dest::Skip && !self.control(word, number) && ignorable {
                        self.state.dest = Dest::Skip;
                    }
                }
            }
            // Kept with the bytes: it can be the second half of a two-byte character.
            Token::Symbol(symbol @ (b'{' | b'}' | b'\\')) if self.skip == 0 && self.state.dest != Dest::Skip => self.bytes.push(symbol),
            Token::Symbol(symbol) => {
                self.flush_bytes();
                self.symbol(symbol);
            }
            Token::Byte(byte) => match self.skip {
                0 => self.bytes.push(byte),
                _ => self.skip -= 1,
            },
            Token::Text(text) => {
                let skipped = usize::from(self.skip).min(text.len());
                self.skip -= skipped as u8;
                let text = text.get(skipped..).unwrap_or_default();
                if self.state.dest == Dest::Picture {
                    self.hex(text);
                } else if self.state.dest != Dest::Skip {
                    self.bytes.extend_from_slice(text);
                }
            }
            Token::Binary(data) => {
                if self.state.dest == Dest::Picture
                    && let Some(picture) = self.pictures.last_mut()
                {
                    picture.data.extend_from_slice(data);
                }
            }
        }
        Ok(true)
    }

    fn symbol(&mut self, symbol: u8) {
        if symbol == b'*' {
            self.ignorable = true;
            return;
        }
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        match symbol {
            b'~' => self.text("\u{a0}"),
            b'-' => self.text("\u{ad}"),
            b'_' => self.text("\u{2011}"),
            b'\r' | b'\n' => {
                self.control("par", None);
            }
            b'\t' => self.text("\t"),
            _ => {}
        }
    }

    pub fn flush_bytes(&mut self) {
        if self.bytes.is_empty() {
            return;
        }
        let bytes = std::mem::take(&mut self.bytes);
        let font = match self.state.dest {
            Dest::FontTable => Some(self.font),
            Dest::Text => Some(self.state.chr.font.unwrap_or(self.default_font)),
            _ => None,
        };
        let page = font.and_then(|f| self.header.font_page(f)).unwrap_or(self.page);
        // A symbol font's own name is ordinary text.
        let page = if self.state.dest == Dest::FontTable && page == codepage::SYMBOL { self.page } else { page };
        let text = codepage::decode(page, &bytes);
        self.text(&text);
    }

    /// A character given by its UTF-16 code.
    pub fn unicode(&mut self, number: i32) {
        let unit = (number.rem_euclid(0x1_0000)) as u16;
        self.skip = self.state.uc;
        let high = self.surrogate.take();
        match unit {
            0xd800..=0xdbff => self.surrogate = Some(unit),
            _ => {
                let units = high.into_iter().chain([unit]);
                let text: String = char::decode_utf16(units).filter_map(std::result::Result::ok).collect();
                self.text(&text);
            }
        }
    }

    /// Text for the current destination.
    pub fn text(&mut self, text: &str) {
        match self.state.dest {
            Dest::Text => self.story_text(text),
            Dest::Skip | Dest::Shape | Dest::OldList | Dest::ListTable | Dest::OverrideTable | Dest::Picture => {}
            Dest::FontTable => self.font_name(text),
            Dest::ColorTable => {
                for _ in text.matches(';') {
                    let rgb = std::mem::take(&mut self.rgb);
                    let color = rgb.iter().any(Option::is_some).then(|| {
                        let [r, g, b] = rgb.map(Option::unwrap_or_default);
                        Color::rgb(r, g, b)
                    });
                    if self.header.colors.len() < 4_096 {
                        self.header.colors.push(color);
                    }
                }
            }
            Dest::RevisionTable => {
                for part in text.split_inclusive(';') {
                    self.push_buffer(part.trim_end_matches(';'));
                    if part.ends_with(';') && self.header.authors.len() < 1_000 {
                        let name = std::mem::take(&mut self.buffer);
                        self.header.authors.push(name);
                    }
                }
            }
            Dest::LevelText => {
                if let Some(level) = self.header.lists.last_mut().and_then(|l| l.levels.last_mut()) {
                    level.text.extend(text.chars().take(64usize.saturating_sub(level.text.len())));
                }
            }
            _ => self.push_buffer(text),
        }
    }

    pub fn push_buffer(&mut self, text: &str) {
        if self.buffer.len() + text.len() <= MAX_BUFFER {
            self.buffer.push_str(text);
        }
    }

    fn font_name(&mut self, text: &str) {
        for part in text.split_inclusive(';') {
            self.push_buffer(part.trim_end_matches(';'));
            if part.ends_with(';') {
                self.commit_font();
            }
        }
    }

    pub fn commit_font(&mut self) {
        let name = std::mem::take(&mut self.buffer);
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(100).collect();
        if !name.is_empty() && self.header.fonts.len() < 4_096 {
            self.header.fonts.entry(self.font).or_default().name = name;
        }
    }
}

/// Old-style list groups set the list of the paragraph around them.
fn parent_with_pn(mut parent: State, closed: &State) -> State {
    if closed.opened == Some(Opened::OldList) {
        parent.par.list = closed.par.list;
    }
    parent
}
