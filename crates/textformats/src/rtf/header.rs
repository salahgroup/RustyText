//! The tables at the head of a file: fonts, colours, lists.

use super::codepage;
use super::props::table_color;
use crate::build;
use rt_core::Color;
use rt_document::{Document, ListDef, ListId, ListLevel, ListRef, Marker, NumberFormat, ParaProps};
use std::collections::HashMap;

#[derive(Default, Clone)]
pub(super) struct Font {
    pub name: String,
    /// `None` uses the document's code page.
    pub page: Option<u16>,
}

/// A list level being read.
#[derive(Default)]
pub(super) struct Level {
    pub format: i32,
    pub start: u32,
    /// `\leveltext`: a length, then characters where 0 to 8 stand for level numbers.
    pub text: Vec<char>,
    pub indent: Option<i32>,
    pub first: Option<i32>,
}

#[derive(Default)]
pub(super) struct List {
    pub id: i32,
    pub levels: Vec<Level>,
}

#[derive(Default)]
pub(super) struct Header {
    pub fonts: HashMap<i32, Font>,
    pub colors: Vec<Option<Color>>,
    pub lists: Vec<List>,
    /// `\ls` number to list id.
    pub overrides: HashMap<i32, i32>,
    /// Lists already added to the document, by list id.
    pub made: HashMap<i32, ListId>,
    /// `\ls` numbers that start their list again, with the value.
    pub restarts: HashMap<i32, u32>,
    pub pending_restart: Option<u32>,
    pub authors: Vec<String>,
}

impl Header {
    pub fn font_name(&self, n: i32) -> Option<String> {
        self.fonts.get(&n).map(|f| f.name.clone()).filter(|n| !n.is_empty())
    }

    pub fn font_page(&self, n: i32) -> Option<u16> {
        self.fonts.get(&n).and_then(|f| f.page)
    }

    pub fn color(&self, n: i32) -> Option<Color> {
        table_color(&self.colors, n)
    }

    pub fn set_charset(&mut self, font: i32, charset: i32) {
        if let Some(page) = codepage::of_charset(charset) {
            self.fonts.entry(font).or_default().page = Some(page);
        }
    }

    /// Whether the list level puts anything before its paragraphs.
    pub fn shows_marker(&self, doc: &Document, at: ListRef) -> bool {
        let level = doc.lists.get(&at.list).and_then(|d| d.levels.get(usize::from(at.level)));
        level.is_some_and(|l| match &l.marker {
            Marker::None => false,
            Marker::Number { format, template } => *format != NumberFormat::None && !template.is_empty(),
            Marker::Bullet(_) => true,
        })
    }

    /// The document list for `\ls`, made on first use.
    pub fn list(&mut self, doc: &mut Document, ls: i32) -> ListId {
        // Numbers without an entry in the list table stand for themselves.
        let key = self.overrides.get(&ls).copied().unwrap_or(ls);
        if let Some(&id) = self.made.get(&key) {
            return id;
        }
        let source = self.lists.iter().find(|l| l.id == key);
        let mut def = ListDef::numbers();
        for (i, (spec, out)) in source.into_iter().flat_map(|l| &l.levels).zip(&mut def.levels).enumerate() {
            level_def(spec, i as u8, out);
        }
        if ls == -1 {
            def = ListDef::bullets();
        }
        let id = build::add_list(doc, def);
        self.made.insert(key, id);
        id
    }
}

fn level_def(spec: &Level, level: u8, out: &mut ListLevel) {
    let length = spec.text.first().map_or(0, |&c| u32::from(c).min(64) as usize);
    let template: String = spec
        .text
        .iter()
        .skip(1)
        .take(length)
        .map(|&c| if u32::from(c) < 9 { format!("%{}", u32::from(c) + 1) } else { c.to_string() })
        .collect();
    out.marker = match spec.format {
        23 => {
            let (marker, _) = build::marker_from_text(&template, level);
            marker
        }
        255 => Marker::None,
        other => {
            let format = match other {
                1 => NumberFormat::UpperRoman,
                2 => NumberFormat::LowerRoman,
                3 => NumberFormat::UpperLetter,
                4 => NumberFormat::LowerLetter,
                5 => NumberFormat::Ordinal,
                22 => NumberFormat::DecimalZero,
                _ => NumberFormat::Decimal,
            };
            Marker::Number { format, template }
        }
    };
    out.start = spec.start;
    out.para = ParaProps {
        indent_start: spec.indent.map(super::props::twips).or(out.para.indent_start),
        indent_first: spec.first.map(super::props::twips).or(out.para.indent_first),
        ..ParaProps::default()
    };
}
