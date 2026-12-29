//! `styles.xml`: document defaults and named styles.

use super::props::{borders, char_props, para_props, raise};
use super::table::table_props;
use crate::drawingml::Theme;
use crate::names::BUILT_IN_STYLES;
use crate::values::on;
use crate::xml::Element;
use rt_core::Length;
use rt_document::{CharProps, Style, StyleId, StyleKind, StyleSheet, VerticalPosition};
use std::collections::{HashMap, HashSet};

const MAX_STYLES: usize = 4000;
const MAX_CHAIN: usize = 32;
const MAX_TABLE_STYLE: usize = 2000;

/// The styles of a file and what the model cannot hold of them.
#[derive(Default)]
pub(super) struct Styles {
    pub sheet: StyleSheet,
    /// Identifier in the file to identifier in the model.
    ids: HashMap<String, StyleId>,
    /// Table styles by model identifier, for conditional formatting.
    pub tables: HashMap<StyleId, Element>,
    /// `w:numPr` of paragraph styles, resolved once the numbering is read.
    pub numbered: Vec<(StyleId, Option<i64>, Option<i64>, String)>,
    pub default_table: Option<StyleId>,
}

impl Styles {
    /// Model identifier of a style of the file.
    pub fn id(&self, file_id: &str) -> StyleId {
        self.ids.get(file_id).cloned().unwrap_or_else(|| StyleId(file_id.to_owned()))
    }

    /// The table style and its ancestors, farthest first.
    pub fn table_chain(&self, id: Option<&StyleId>) -> Vec<&Element> {
        let mut out = Vec::new();
        let chain = id.map(|i| (i, self.sheet.chain(i)));
        if let Some((id, chain)) = chain {
            let mut next = Some(id.clone());
            for style in chain {
                out.extend(next.and_then(|i| self.tables.get(&i)));
                next = style.based_on.clone();
            }
        }
        out.reverse();
        out
    }
}

fn size(e: &Element) -> usize {
    1 + e.elements().map(size).sum::<usize>()
}

fn name_of(e: &Element) -> &str {
    e.child_val("w:name").or_else(|| e.attr("w:styleId")).unwrap_or_default()
}

/// Gives the built-in styles of Word the identifiers the rest of the application expects.
fn assign_ids(root: &Element, styles: &mut Styles) {
    let mut taken = HashSet::new();
    let mut plan = Vec::new();
    for e in root.elements().filter(|e| e.name == "w:style").take(MAX_STYLES) {
        let Some(file_id) = e.attr("w:styleId") else { continue };
        let default = e.attr("w:default").is_some_and(|v| on(Some(v)));
        let wanted = if default && e.attr("w:type") == Some("paragraph") {
            Some("Normal")
        } else {
            BUILT_IN_STYLES.iter().find(|(n, ..)| n.eq_ignore_ascii_case(name_of(e))).map(|(_, id, _)| *id)
        };
        if default && e.attr("w:type") == Some("table") {
            styles.default_table = Some(StyleId(file_id.to_owned()));
        }
        match wanted {
            Some(id) if taken.insert(id.to_owned()) => {
                styles.ids.insert(file_id.to_owned(), StyleId(id.to_owned()));
            }
            _ => plan.push(file_id),
        }
    }
    for file_id in plan {
        let mut id = file_id.to_owned();
        while !taken.insert(id.clone()) {
            id.push('_');
        }
        styles.ids.insert(file_id.to_owned(), StyleId(id));
    }
    styles.default_table = styles.default_table.take().map(|id| styles.id(&id.0));
}

/// Character properties of a style, its `w:position` resolved against its own size.
fn style_chars(rpr: &Element, theme: &Theme) -> CharProps {
    let mut props = char_props(rpr, theme).0;
    if let Some(up) = raise(rpr) {
        let size = props.size.unwrap_or(Length::pt(11.0));
        props.position = Some(VerticalPosition::Custom { raise: up.0 as f64 / size.0.max(1) as f64, scale: 1.0 });
    }
    props
}

fn style(e: &Element, styles: &Styles, theme: &Theme) -> Option<(StyleId, Style)> {
    let kind = match e.attr("w:type").unwrap_or("paragraph") {
        "paragraph" => StyleKind::Paragraph,
        "character" => StyleKind::Character,
        "table" => StyleKind::Table,
        _ => return None,
    };
    let file_id = e.attr("w:styleId")?;
    let id = styles.id(file_id);
    let name = name_of(e);
    let name = BUILT_IN_STYLES.iter().find(|(n, ..)| n.eq_ignore_ascii_case(name)).map_or(name, |b| b.2);
    let mut style = Style::new(name, kind);
    style.based_on = e.child_val("w:basedOn").map(|v| styles.id(v));
    style.next = e.child_val("w:next").map(|v| styles.id(v)).filter(|n| *n != id);
    style.para = e.child("w:pPr").map(|p| para_props(p, theme)).unwrap_or_default();
    style.char = e.child("w:rPr").map(|r| style_chars(r, theme)).unwrap_or_default();
    style.built_in = !e.attr("w:customStyle").is_some_and(|v| on(Some(v)));
    style.hidden = e.child("w:semiHidden").or_else(|| e.child("w:hidden")).is_some_and(|h| on(h.val()));
    Some((id, style))
}

/// Table properties of a table style, inherited ones included.
fn table_style_props(id: &StyleId, styles: &Styles, theme: &Theme) -> rt_document::TableProps {
    let mut props = rt_document::TableProps::default();
    for source in styles.table_chain(Some(id)) {
        if let Some(tbl) = source.child("w:tblPr") {
            table_props(tbl, theme, &mut props);
        }
        if let Some(b) = source.path(&["w:tcPr", "w:tcBorders"]) {
            props.borders = borders(b, theme);
        }
    }
    props
}

/// Breaks `basedOn` chains that loop or are absurdly long, so that resolving formats stays cheap.
fn limit_chains(sheet: &mut StyleSheet) {
    let ids: Vec<StyleId> = sheet.styles.keys().cloned().collect();
    for id in ids {
        let mut seen = vec![id.clone()];
        while let Some(parent) = seen.last().and_then(|i| sheet.styles.get(i)).and_then(|s| s.based_on.clone()) {
            if seen.len() >= MAX_CHAIN || seen.contains(&parent) {
                if let Some(s) = seen.last().and_then(|i| sheet.styles.get_mut(i)) {
                    s.based_on = None;
                }
                break;
            }
            seen.push(parent);
        }
    }
}

fn defaults(root: &Element, theme: &Theme, sheet: &mut StyleSheet) {
    let rpr = root.path(&["w:docDefaults", "w:rPrDefault", "w:rPr"]);
    let ppr = root.path(&["w:docDefaults", "w:pPrDefault", "w:pPr"]);
    sheet.default_char = rpr.map(|r| style_chars(r, theme)).unwrap_or_default();
    sheet.default_para = ppr.map(|p| para_props(p, theme)).unwrap_or_default();
    // What Word assumes when a file says nothing.
    sheet.default_char.font.get_or_insert_with(|| "Times New Roman".into());
    sheet.default_char.size.get_or_insert(Length::pt(10.0));
    sheet.default_char.kerning.get_or_insert(false);
}

pub(super) fn read(root: Option<&Element>, theme: &Theme) -> Styles {
    let mut styles = Styles::default();
    let empty = Element::new("w:styles");
    let root = root.unwrap_or(&empty);
    defaults(root, theme, &mut styles.sheet);
    assign_ids(root, &mut styles);
    for e in root.elements().filter(|e| e.name == "w:style").take(MAX_STYLES) {
        let Some((id, style)) = style(e, &styles, theme) else { continue };
        // Conditions are read again for every cell: a monstrous style is not worth that.
        if style.kind == StyleKind::Table && size(e) <= MAX_TABLE_STYLE {
            styles.tables.insert(id.clone(), e.clone());
        }
        if let Some(num) = e.path(&["w:pPr", "w:numPr"]) {
            let get = |n| num.child_val(n).and_then(crate::values::int);
            styles.numbered.push((id.clone(), get("w:numId"), get("w:ilvl"), e.attr("w:styleId").unwrap_or_default().to_owned()));
        }
        styles.sheet.styles.insert(id, style);
    }
    styles.sheet.styles.entry(StyleId::normal()).or_insert_with(|| Style::new("Normal", StyleKind::Paragraph));
    limit_chains(&mut styles.sheet);
    let tables: Vec<StyleId> = styles.tables.keys().cloned().collect();
    for id in tables {
        let props = table_style_props(&id, &styles, theme);
        if let Some(s) = styles.sheet.styles.get_mut(&id) {
            s.table = Some(props);
        }
    }
    styles
}
