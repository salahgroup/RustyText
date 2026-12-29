//! Styles of the file, and the reduction of full RTF formats to what differs from the style.

use super::props::{Chr, Par};
use rt_core::Length;
use rt_document::{
    Alignment, CharFormat, CharProps, Document, LineSpacing, ParaFormat, ParaProps, Paragraph, Run, Style, StyleId, StyleKind, Underline,
    UnderlineStyle, VerticalPosition,
};
use std::collections::HashMap;
use std::sync::Arc;

/// A `\stylesheet` entry.
#[derive(Default)]
pub(super) struct Entry {
    pub number: i32,
    pub character: bool,
    pub based_on: Option<i32>,
    pub next: Option<i32>,
    pub name: String,
    pub chr: Chr,
    pub par: Par,
}

/// What RTF assumes when nothing is said.
pub(super) fn defaults(font: String) -> CharProps {
    CharProps { font: Some(font), size: Some(Length::pt(12.0)), ..CharProps::default() }
}

#[derive(Default)]
pub(super) struct Styles {
    pub paragraph: HashMap<i32, StyleId>,
    pub character: HashMap<i32, StyleId>,
    /// Resolved format of a paragraph style with a character style.
    cache: HashMap<(StyleId, Option<StyleId>), CharFormat>,
}

/// Identifier of a style from the name RTF gives it.
fn style_id(name: &str) -> StyleId {
    let low = name.to_ascii_lowercase();
    if let Some(level) = low.strip_prefix("heading ").and_then(|l| l.parse::<u8>().ok()).filter(|l| (1..=9).contains(l)) {
        return StyleId::heading(level);
    }
    let known = match low.as_str() {
        "normal" | "standard" | "default paragraph style" => "Normal",
        "title" => "Title",
        "subtitle" => "Subtitle",
        "quote" | "quotations" => "Quote",
        "caption" => "Caption",
        "header" => "Header",
        "footer" => "Footer",
        "footnote text" | "footnote" => "FootnoteText",
        "footnote reference" => "FootnoteReference",
        "hyperlink" | "internet link" => "Hyperlink",
        "strong" | "strong emphasis" => "Strong",
        "emphasis" => "Emphasis",
        "list paragraph" => "ListParagraph",
        _ => return StyleId(name.chars().filter(|c| c.is_alphanumeric()).take(100).collect()),
    };
    known.into()
}

fn changed<T: PartialEq>(value: T, base: T) -> Option<T> {
    (value != base).then_some(value)
}

/// The properties that turn `base` into the RTF format `rtf`, where an absent value means off.
pub(super) fn diff_char(rtf: &CharProps, default_font: &str, base: &CharFormat) -> CharProps {
    let plain = Underline { style: UnderlineStyle::None, color: None, words_only: false };
    CharProps {
        font: changed(rtf.font.clone().unwrap_or_else(|| default_font.to_owned()), base.font.clone()),
        font_asian: None,
        font_complex: None,
        size: changed(rtf.size.unwrap_or(Length::pt(12.0)), base.size),
        bold: changed(rtf.bold.unwrap_or(false), base.bold),
        italic: changed(rtf.italic.unwrap_or(false), base.italic),
        underline: changed(rtf.underline.unwrap_or(plain), base.underline),
        strike: changed(rtf.strike.unwrap_or(false), base.strike),
        double_strike: changed(rtf.double_strike.unwrap_or(false), base.double_strike),
        color: changed(rtf.color.flatten(), base.color),
        highlight: changed(rtf.highlight.flatten(), base.highlight),
        position: changed(rtf.position.unwrap_or(VerticalPosition::Baseline), base.position),
        small_caps: changed(rtf.small_caps.unwrap_or(false), base.small_caps),
        all_caps: changed(rtf.all_caps.unwrap_or(false), base.all_caps),
        hidden: changed(rtf.hidden.unwrap_or(false), base.hidden),
        outline: changed(rtf.outline.unwrap_or(false), base.outline),
        shadow: changed(rtf.shadow.unwrap_or(false), base.shadow),
        spacing: changed(rtf.spacing.unwrap_or_default(), base.spacing),
        scale: changed(rtf.scale.unwrap_or(1.0), base.scale),
        kerning: rtf.kerning.filter(|&k| k != base.kerning),
        language: rtf.language.clone().filter(|l| *l != base.language),
    }
}

/// Like [`diff_char`]; indents left unsaid by a list paragraph come from its list.
pub(super) fn diff_para(rtf: &ParaProps, listed: bool, base: &ParaFormat) -> ParaProps {
    let zero = Length::ZERO;
    let indent = |value: Option<Length>, base| match value {
        None if listed => None,
        value => changed(value.unwrap_or(zero), base),
    };
    let tabs = rtf.tabs.clone().map(|mut t| {
        t.sort_by_key(|t| t.position);
        t
    });
    ParaProps {
        alignment: changed(rtf.alignment.unwrap_or(Alignment::Start), base.alignment),
        indent_start: indent(rtf.indent_start, base.indent_start),
        indent_end: changed(rtf.indent_end.unwrap_or(zero), base.indent_end),
        indent_first: indent(rtf.indent_first, base.indent_first),
        space_before: changed(rtf.space_before.unwrap_or(zero), base.space_before),
        space_after: changed(rtf.space_after.unwrap_or(zero), base.space_after),
        contextual_spacing: changed(rtf.contextual_spacing.unwrap_or(false), base.contextual_spacing),
        line_spacing: changed(rtf.line_spacing.unwrap_or(LineSpacing::Proportional(1.0)), base.line_spacing),
        tabs: tabs.filter(|t| *t != base.tabs),
        keep_with_next: changed(rtf.keep_with_next.unwrap_or(false), base.keep_with_next),
        keep_together: changed(rtf.keep_together.unwrap_or(false), base.keep_together),
        page_break_before: changed(rtf.page_break_before.unwrap_or(false), base.page_break_before),
        orphans: changed(rtf.orphans.unwrap_or(0), base.orphans),
        widows: changed(rtf.widows.unwrap_or(0), base.widows),
        hyphenate: rtf.hyphenate.filter(|&h| h != base.hyphenate),
        right_to_left: changed(rtf.right_to_left.unwrap_or(false), base.right_to_left),
        borders: changed(rtf.borders.unwrap_or_default(), base.borders),
        shading: changed(rtf.shading.unwrap_or_default(), base.shading),
        outline_level: rtf.outline_level.filter(|&o| o != base.outline_level),
        drop_cap: None,
    }
}

impl Styles {
    /// Adds the entries to the document, parents before children.
    pub fn define(&mut self, doc: &mut Document, entries: Vec<Entry>, default_font: &str) {
        for entry in &entries {
            let id = style_id(&entry.name);
            let map = if entry.character { &mut self.character } else { &mut self.paragraph };
            map.insert(entry.number, id);
        }
        let mut done: Vec<i32> = Vec::new();
        for _ in 0..16 {
            for entry in &entries {
                let ready = entry.based_on.is_none_or(|b| b == entry.number || done.contains(&b) || !entries.iter().any(|e| e.number == b));
                if ready && !done.contains(&entry.number) {
                    done.push(entry.number);
                    self.define_one(doc, entry, default_font);
                }
            }
        }
    }

    fn define_one(&mut self, doc: &mut Document, entry: &Entry, default_font: &str) {
        let map = if entry.character { &self.character } else { &self.paragraph };
        let Some(id) = map.get(&entry.number).cloned() else { return };
        let based_on = entry.based_on.and_then(|b| map.get(&b)).filter(|&b| *b != id).cloned();
        let kind = if entry.character { StyleKind::Character } else { StyleKind::Paragraph };
        let mut style = Style::new(&entry.name, kind);
        style.built_in = doc.styles.styles.get(&id).is_some_and(|s| s.built_in);
        style.next = entry.next.and_then(|n| map.get(&n)).filter(|&n| *n != id).cloned();
        style.based_on = based_on.clone();
        if entry.character {
            // A character style only says what it changes.
            style.char = entry.chr.props.clone();
            Arc::make_mut(&mut doc.styles).styles.insert(id, style);
            return;
        }
        Arc::make_mut(&mut doc.styles).styles.insert(id.clone(), style);
        let probe = Paragraph { style: id.clone(), ..Paragraph::default() };
        let char = diff_char(&entry.chr.props, default_font, &doc.mark_format(&probe));
        let para = diff_para(&entry.par.props, false, &doc.para_format(&probe));
        if let Some(style) = Arc::make_mut(&mut doc.styles).styles.get_mut(&id) {
            (style.char, style.para) = (char, para);
        }
    }

    /// Direct character formatting of a run in a paragraph of style `para`.
    pub fn run_props(&mut self, doc: &Document, para: &StyleId, run: Option<&StyleId>, rtf: &CharProps, font: &str) -> CharProps {
        let base = self.cache.entry((para.clone(), run.cloned())).or_insert_with(|| {
            let probe = Paragraph { style: para.clone(), ..Paragraph::default() };
            doc.char_format(&probe, &Run { len: 0, style: run.cloned(), props: CharProps::default() })
        });
        diff_char(rtf, font, base)
    }
}
