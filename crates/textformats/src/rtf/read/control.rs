//! One control word at a time.

use super::{Dest, Opened, Reader};
use crate::build;
use crate::rtf::codepage;
use crate::rtf::header::{Level, List};
use crate::rtf::objects::{Field, Picture};
use crate::rtf::props::{self, Edge, Side, border_word, twips};
use crate::rtf::tables::{CellDef, RowDef, Story};
use rt_document::{CellMerge, CellVertical, Inline, Section, SectionStart, Shading};

/// Destinations whose content is of no use.
const SKIPPED: [&str; 24] = [
    "filetbl",
    "pgdsctbl",
    "pntext",
    "listtext",
    "nonshppict",
    "shprslt",
    "objdata",
    "objclass",
    "themedata",
    "colorschememapping",
    "datastore",
    "latentstyles",
    "xmlnstbl",
    "rsidtbl",
    "generator",
    "ftnsep",
    "ftnsepc",
    "aftnsep",
    "aftnsepc",
    "ftncn",
    "do",
    "xe",
    "tc",
    "private",
];

impl Reader {
    /// False when the word is unknown.
    pub(super) fn control(&mut self, word: &str, number: Option<i32>) -> bool {
        if self.destination(word) || self.character(word, number) {
            return true;
        }
        let n = number.unwrap_or(0);
        match self.state.dest {
            Dest::FontTable => self.font_word(word, n),
            Dest::ColorTable => self.color_word(word, n),
            Dest::ListTable | Dest::LevelText | Dest::OverrideTable => self.list_word(word, n),
            Dest::StyleSheet => self.style_word(word, n) || self.format_word(word, number),
            Dest::OldList => self.old_list_word(word),
            Dest::Picture => self.picture_word(word, n),
            _ => self.format_word(word, number) || self.table_word(word, n) || self.page_word(word, n),
        }
    }

    fn format_word(&mut self, word: &str, number: Option<i32>) -> bool {
        props::char_word(&mut self.state.chr, &self.header, word, number)
            || props::para_word(&mut self.state.par, &self.header, word, number)
    }

    fn open_buffer(&mut self, dest: Dest) {
        self.state.dest = dest;
        self.state.opened = Some(Opened::Buffer);
        self.buffer.clear();
    }

    fn open_story(&mut self, opened: Opened) {
        if self.stories.len() >= 4 {
            self.state.dest = Dest::Skip;
            return;
        }
        self.stories.push(Story::default());
        self.state.dest = Dest::Text;
        self.state.opened = Some(opened);
        self.state.par = Default::default();
    }

    fn destination(&mut self, word: &str) -> bool {
        match word {
            "fonttbl" => self.state.dest = Dest::FontTable,
            "colortbl" => self.state.dest = Dest::ColorTable,
            "stylesheet" => self.state.dest = Dest::StyleSheet,
            "listtable" => self.state.dest = Dest::ListTable,
            "listoverridetable" => self.state.dest = Dest::OverrideTable,
            "revtbl" => self.open_buffer(Dest::RevisionTable),
            "info" => self.state.dest = Dest::Info,
            "title" | "subject" | "author" | "keywords" | "doccomm" | "operator" if self.state.dest == Dest::Info => {
                self.open_buffer(Dest::Info);
                self.shape_name = word.to_owned();
            }
            "pict" => {
                self.state.dest = Dest::Picture;
                self.state.opened = Some(Opened::Picture);
                if self.pictures.len() < 4 {
                    self.pictures.push(Picture::default());
                }
            }
            "field" => {
                self.state.opened = Some(Opened::Field);
                if self.fields.len() < 16 {
                    self.fields.push(Field::default());
                } else {
                    self.state.opened = None;
                }
            }
            "fldinst" => self.open_buffer(Dest::Instruction),
            "fldrslt" => self.field_result(),
            "bkmkstart" => self.open_buffer(Dest::BookmarkStart),
            "bkmkend" => self.open_buffer(Dest::BookmarkEnd),
            "footnote" => self.open_story(Opened::Note { endnote: false }),
            "header" | "headerr" => self.open_story(Opened::HeaderFooter { footer: false, which: 0 }),
            "headerf" => self.open_story(Opened::HeaderFooter { footer: false, which: 1 }),
            "headerl" => self.open_story(Opened::HeaderFooter { footer: false, which: 2 }),
            "footer" | "footerr" => self.open_story(Opened::HeaderFooter { footer: true, which: 0 }),
            "footerf" => self.open_story(Opened::HeaderFooter { footer: true, which: 1 }),
            "footerl" => self.open_story(Opened::HeaderFooter { footer: true, which: 2 }),
            "annotation" => self.open_story(Opened::Comment),
            "atnauthor" => self.open_buffer(Dest::Author),
            "atnid" => self.open_buffer(Dest::Date),
            "atrfstart" => self.open_buffer(Dest::RangeStart),
            "atrfend" => self.open_buffer(Dest::RangeEnd),
            "atnref" => self.open_buffer(Dest::RangeEnd),
            "shpinst" | "picprop" => self.state.dest = Dest::Shape,
            "shppict" | "result" | "shp" | "shpgrp" | "object" => {}
            "shptxt" => self.state.dest = Dest::Text,
            "sn" => self.open_buffer(Dest::ShapeName),
            "sv" => self.open_buffer(Dest::ShapeValue),
            "pn" => {
                self.state.dest = Dest::OldList;
                self.state.opened = Some(Opened::OldList);
            }
            "nesttableprops" => {
                self.nested_row = true;
                self.state.dest = Dest::Text;
            }
            "nonesttables" => self.state.dest = Dest::Skip,
            _ if SKIPPED.contains(&word) => self.state.dest = Dest::Skip,
            _ => return false,
        }
        true
    }

    /// Words that put a character or end something.
    fn character(&mut self, word: &str, number: Option<i32>) -> bool {
        let text = match word {
            "tab" => "\t",
            "line" | "softline" | "lbr" => "\n",
            "emdash" => "—",
            "endash" => "–",
            "emspace" => "\u{2003}",
            "enspace" => "\u{2002}",
            "qmspace" => "\u{2005}",
            "bullet" => "•",
            "lquote" => "‘",
            "rquote" => "’",
            "ldblquote" => "“",
            "rdblquote" => "”",
            "zwj" => "\u{200d}",
            "zwnj" => "\u{200c}",
            "ltrmark" => "\u{200e}",
            "rtlmark" => "\u{200f}",
            _ => return self.structure(word, number),
        };
        self.text(text);
        true
    }

    fn structure(&mut self, word: &str, number: Option<i32>) -> bool {
        let in_story = self.state.dest == Dest::Text;
        match word {
            "u" => self.unicode(number.unwrap_or(0)),
            "uc" => self.state.uc = number.unwrap_or(1).clamp(0, 20) as u8,
            "ansi" => self.page = 1252,
            "mac" => self.page = 10000,
            "pc" => self.page = 437,
            "pca" => self.page = 850,
            "ansicpg" => self.page = number.and_then(|n| u16::try_from(n).ok()).filter(|&p| p != codepage::SYMBOL).unwrap_or(1252),
            "par" if in_story => self.end_paragraph(),
            "cell" if in_story => {
                self.paragraph(1);
                self.story().end_cell(1);
            }
            "nestcell" if in_story => {
                self.nest_level = (self.state.par.depth as usize).max(2);
                self.paragraph(self.nest_level);
                let level = self.nest_level;
                self.story().end_cell(level);
            }
            "row" if in_story => {
                let def = self.rows[0].clone();
                self.story().end_row(1, def);
            }
            "nestrow" if in_story => {
                let (def, level) = (self.rows[1].clone(), self.nest_level);
                self.story().end_row(level, def);
                self.nested_row = false;
            }
            "page" if in_story => self.inline(Inline::PageBreak),
            "column" if in_story => self.inline(Inline::ColumnBreak),
            "sect" if in_story && self.stories.len() == 1 => self.end_section(),
            "chftn" => self.drop_space = self.stories.len() > 1,
            "chpgn" if in_story => self.page_number(),
            _ => return false,
        }
        true
    }

    fn end_section(&mut self) {
        self.end_pending();
        let blocks = self.story().take_blocks();
        let mut page = self.section.page.clone();
        (page.header, page.footer, page.number_start) = (Default::default(), Default::default(), None);
        let next = Section { page, start: self.section.start, ..Section::default() };
        let mut done = std::mem::replace(&mut self.section, next);
        done.blocks = build::close_blocks(blocks);
        if self.sections.len() < 1_000 {
            self.sections.push(done);
        }
    }

    fn font_word(&mut self, word: &str, n: i32) -> bool {
        match word {
            "f" => {
                self.font = n;
                self.buffer.clear();
            }
            "fcharset" => self.header.set_charset(self.font, n),
            "cpg" => {
                if let Ok(page) = u16::try_from(n) {
                    self.header.fonts.entry(self.font).or_default().page = Some(page);
                }
            }
            "panose" | "falt" | "fontemb" | "fontfile" => self.state.dest = Dest::Skip,
            _ => return false,
        }
        true
    }

    fn color_word(&mut self, word: &str, n: i32) -> bool {
        let channel = match word {
            "red" => 0,
            "green" => 1,
            "blue" => 2,
            _ => return false,
        };
        if let Some(c) = self.rgb.get_mut(channel) {
            *c = Some(n.clamp(0, 255) as u8);
        }
        true
    }

    fn style_word(&mut self, word: &str, n: i32) -> bool {
        match word {
            "cs" | "ds" | "ts" => {
                let entry = self.entry();
                (entry.number, entry.character) = (n, word == "cs");
            }
            "sbasedon" => self.entry().based_on = (n != 222).then_some(n),
            "snext" => self.entry().next = Some(n),
            _ => return false,
        }
        true
    }

    fn list_word(&mut self, word: &str, n: i32) -> bool {
        let overrides = self.state.dest == Dest::OverrideTable;
        match word {
            "list" if !overrides && self.header.lists.len() < 2_000 => self.header.lists.push(List::default()),
            "listlevel" if !overrides => {
                if let Some(list) = self.header.lists.last_mut().filter(|l| l.levels.len() < 9) {
                    list.levels.push(Level { start: 1, ..Level::default() });
                    self.list_level_open = true;
                }
            }
            "listoverride" if overrides => self.header.pending_restart = None,
            "levelstartat" if overrides => self.header.pending_restart = u32::try_from(n).ok(),
            "lfolevel" | "listoverridestartat" | "listoverridecount" if overrides => {}
            "listid" if overrides => self.shape_name = n.to_string(),
            "listid" => {
                if let Some(list) = self.header.lists.last_mut() {
                    list.id = n;
                }
            }
            "ls" if overrides && self.header.overrides.len() < 4_000 => {
                if let Ok(id) = self.shape_name.parse() {
                    self.header.overrides.insert(n, id);
                }
                if let Some(start) = self.header.pending_restart.take() {
                    self.header.restarts.insert(n, start);
                }
            }
            "leveltext" => self.state.dest = Dest::LevelText,
            "levelnumbers" | "listname" => self.state.dest = Dest::Skip,
            _ => {
                let Some(level) = self.header.lists.last_mut().and_then(|l| l.levels.last_mut()) else { return false };
                match word {
                    "levelnfc" | "levelnfcn" => level.format = n,
                    "levelstartat" => level.start = u32::try_from(n).unwrap_or(1),
                    "li" | "lin" => level.indent = Some(n),
                    "fi" => level.first = Some(n),
                    _ => return false,
                }
            }
        }
        true
    }

    /// `\pn` numbering of old writers, kept as negative list numbers.
    fn old_list_word(&mut self, word: &str) -> bool {
        let kind = match word {
            "pnlvlblt" => -1,
            "pnlvlbody" | "pnlvlcont" | "pndec" => -2,
            _ => return false,
        };
        if kind == -1 || self.state.par.list != Some(-1) {
            self.state.par.list = Some(kind);
        }
        true
    }

    fn picture_word(&mut self, word: &str, n: i32) -> bool {
        if word == "picprop" {
            return true;
        }
        let Some(picture) = self.pictures.last_mut() else { return false };
        match word {
            "pngblip" => picture.mime = "image/png",
            "jpegblip" => picture.mime = "image/jpeg",
            "emfblip" => picture.mime = "image/x-emf",
            "wmetafile" => picture.mime = "image/x-wmf",
            "dibitmap" | "wbitmap" => picture.mime = "image/bmp",
            "picwgoal" => picture.width = twips(n),
            "pichgoal" => picture.height = twips(n),
            "picscalex" => picture.scale_x = n.clamp(1, 10_000),
            "picscaley" => picture.scale_y = n.clamp(1, 10_000),
            _ => return false,
        }
        true
    }

    fn row(&mut self) -> &mut RowDef {
        &mut self.rows[usize::from(self.nested_row)]
    }

    fn table_word(&mut self, word: &str, n: i32) -> bool {
        let edge = self.state.par.edge;
        if let Edge::Cell(side) = edge {
            let mut borders = self.row().pending.borders;
            if border_word(props::cell_side(&mut borders, side), &self.header, word, n) {
                self.row().pending.borders = borders;
                return true;
            }
        }
        let cell_edge = match word {
            "clbrdrt" => Some(Side::Top),
            "clbrdrb" => Some(Side::Bottom),
            "clbrdrl" => Some(Side::Start),
            "clbrdrr" => Some(Side::End),
            _ => None,
        };
        if let Some(side) = cell_edge {
            self.state.par.edge = Edge::Cell(side);
            return true;
        }
        let color = self.header.color(n);
        let row = self.row();
        match word {
            "trowd" => *row = RowDef::default(),
            "trleft" => row.left = n,
            "trhdr" => row.header = true,
            "trkeep" => row.keep = true,
            "trrh" => row.height = n,
            "clmgf" => {}
            "clmrg" => row.pending.joined = true,
            "clvmgf" => row.pending.merge = CellMerge::Start,
            "clvmrg" => row.pending.merge = CellMerge::Continue,
            "clcbpat" => row.pending.shading = color.map(|c| Shading { fill: Some(c), ..Shading::default() }),
            "clvertalc" => row.pending.vertical = CellVertical::Center,
            "clvertalb" => row.pending.vertical = CellVertical::Bottom,
            "clvertalt" => row.pending.vertical = CellVertical::Top,
            "cellx" => {
                let mut cell: CellDef = std::mem::take(&mut row.pending);
                cell.right = n;
                if row.cells.len() < build::MAX_COLUMNS {
                    row.cells.push(cell);
                }
                self.state.par.edge = Edge::None;
            }
            // Borders of the whole row are repeated on its cells.
            "trbrdrt" | "trbrdrb" | "trbrdrl" | "trbrdrr" | "trbrdrh" | "trbrdrv" => self.state.par.edge = Edge::None,
            _ => return false,
        }
        true
    }

    fn page_word(&mut self, word: &str, n: i32) -> bool {
        let length = twips(n);
        match word {
            "deftab" => self.doc.settings.default_tab = length,
            "facingp" => self.doc.settings.even_odd_headers = true,
            "hyphauto" => self.doc.settings.hyphenate = n != 0,
            "deff" => self.default_font = n,
            "paperw" => (self.setup.size.width, self.section.page.size.width) = (length, length),
            "paperh" => (self.setup.size.height, self.section.page.size.height) = (length, length),
            "margl" => (self.setup.margins.left, self.section.page.margins.left) = (length, length),
            "margr" => (self.setup.margins.right, self.section.page.margins.right) = (length, length),
            "margt" => (self.setup.margins.top, self.section.page.margins.top) = (length, length),
            "margb" => (self.setup.margins.bottom, self.section.page.margins.bottom) = (length, length),
            "gutter" => (self.setup.gutter, self.section.page.gutter) = (length, length),
            "sectd" => {
                let (header, footer) = (std::mem::take(&mut self.section.page.header), std::mem::take(&mut self.section.page.footer));
                self.section.page = self.setup.clone();
                (self.section.page.header, self.section.page.footer) = (header, footer);
                self.section.start = SectionStart::NewPage;
            }
            "sbknone" => self.section.start = SectionStart::Continuous,
            "sbkpage" => self.section.start = SectionStart::NewPage,
            "sbkeven" => self.section.start = SectionStart::EvenPage,
            "sbkodd" => self.section.start = SectionStart::OddPage,
            "sbkcol" => self.section.start = SectionStart::NewColumn,
            "cols" => self.section.page.columns.count = n.clamp(1, 45) as u8,
            "colsx" => self.section.page.columns.gap = length,
            "pgwsxn" => self.section.page.size.width = length,
            "pghsxn" => self.section.page.size.height = length,
            "marglsxn" => self.section.page.margins.left = length,
            "margrsxn" => self.section.page.margins.right = length,
            "margtsxn" => self.section.page.margins.top = length,
            "margbsxn" => self.section.page.margins.bottom = length,
            "headery" => self.section.page.header_distance = length,
            "footery" => self.section.page.footer_distance = length,
            "titlepg" => self.section.page.first_page_differs = true,
            "pgnstarts" => self.section.page.number_start = u32::try_from(n).ok(),
            "ftnalt" => {
                if let Some(crate::rtf::read::Opened::Note { endnote }) = self.state.opened.as_mut() {
                    *endnote = true;
                }
            }
            _ => return false,
        }
        true
    }
}
