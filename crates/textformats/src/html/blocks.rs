//! Tables and lists.

use super::css::{self, Look};
use super::read::{Context, Reader, Template};
use crate::build::{self, MAX_TABLE_DEPTH, TableBuilder};
use rt_core::Length;
use rt_document::{Border, BorderStyle, Borders, Cell, CellVertical, ListDef, ListRef, Marker, NumberFormat, Shading, TableProps};
use scraper::ElementRef;
use std::sync::Arc;

/// Rows of a table in reading order, each with "is a header".
fn rows(table: ElementRef<'_>) -> Vec<(ElementRef<'_>, bool)> {
    let mut out = Vec::new();
    for child in table.child_elements() {
        match child.value().name() {
            "tr" => out.push((child, false)),
            group @ ("thead" | "tbody" | "tfoot") => {
                out.extend(child.child_elements().filter(|e| e.value().name() == "tr").map(|r| (r, group == "thead")))
            }
            _ => {}
        }
    }
    out
}

/// Widths given by `col` elements.
fn column_widths(table: ElementRef<'_>) -> Vec<Length> {
    let columns = table.child_elements().flat_map(|c| match c.value().name() {
        "colgroup" => c.child_elements().collect(),
        _ => vec![c],
    });
    columns
        .filter(|c| c.value().name() == "col")
        .take(build::MAX_COLUMNS)
        .map(|c| {
            let style = c.attr("style").into_iter().flat_map(css::declarations).find(|d| d.0 == "width").map(|d| d.1);
            style.or(c.attr("width")).and_then(|w| css::length(w, Length::pt(11.0))).unwrap_or_default()
        })
        .collect()
}

fn number_attribute(element: ElementRef<'_>, name: &str) -> Option<usize> {
    element.attr(name)?.trim().parse().ok()
}

fn all_borders(line: Border) -> Borders {
    let line = Some(line);
    Borders { top: line, end: line, bottom: line, start: line, inside_horizontal: line, inside_vertical: line }
}

impl<'a> Reader<'a> {
    pub(super) fn table(&mut self, table: ElementRef<'a>, context: &Context, depth: usize) {
        if self.table_depth >= MAX_TABLE_DEPTH {
            return self.children(table, context, depth);
        }
        self.flush();
        for caption in table.child_elements().filter(|e| e.value().name() == "caption") {
            self.element(caption, context, depth + 1);
        }
        self.table_depth += 1;
        let rows = rows(table);
        // Cells are needed before their content, so that a nested table fits in its cell.
        let spans = |row: ElementRef<'_>| {
            row.child_elements()
                .filter(|e| matches!(e.value().name(), "td" | "th"))
                .map(|c| number_attribute(c, "colspan").unwrap_or(1).clamp(1, 1_000))
                .sum::<usize>()
        };
        let columns = rows.iter().map(|r| spans(r.0)).max().unwrap_or(1).clamp(1, build::MAX_COLUMNS);
        let width = self.width;
        let saved = std::mem::take(&mut self.template);
        let mut builder = TableBuilder::default();
        for (row, header) in rows {
            if self.count > build::MAX_BLOCKS {
                break;
            }
            builder.start_row(header);
            let row_context = Context { look: self.look(row, &context.look), ..context.clone() };
            let height = row_context.look.height;
            if let Some(r) = builder.current_row() {
                r.height = height;
            }
            for cell in row.child_elements().filter(|e| matches!(e.value().name(), "td" | "th")) {
                let span = number_attribute(cell, "colspan").unwrap_or(1).clamp(1, columns);
                self.width = width / columns as i64 * span as i64;
                let (made, columns, spanned) = self.cell(cell, &row_context, depth);
                builder.push(made, columns, spanned);
            }
            builder.end_row();
        }
        self.template = saved;
        self.table_depth -= 1;
        let line = Border { style: BorderStyle::Single, width: Length::pt(0.75), color: None, padding: Length::ZERO };
        let bordered = table.attr("border").is_some_and(|b| b.trim() != "0");
        let props = TableProps {
            borders: if bordered { all_borders(line) } else { Borders::default() },
            alignment: context.look.para.alignment,
            ..TableProps::default()
        };
        self.width = width;
        if let Some(made) = builder.finish(&column_widths(table), width, props) {
            self.blocks.push(Arc::new(rt_document::Block::Table(made)));
        }
    }

    /// A cell with its column and row spans.
    fn cell(&mut self, element: ElementRef<'a>, row: &Context, depth: usize) -> (Cell, usize, usize) {
        self.count += 1;
        let mut context = Context { look: self.look(element, &row.look), ..row.clone() };
        let look: &Look = &context.look;
        let mut cell = Cell {
            shading: look.fill.or(row.look.fill).map(|c| Shading { fill: Some(c), ..Shading::default() }),
            borders: look.para.borders.unwrap_or_default(),
            ..Cell::default()
        };
        let style = element.attr("style").unwrap_or_default().to_ascii_lowercase();
        let vertical = css::declarations(&style).find(|d| d.0 == "vertical-align").map(|d| d.1);
        cell.vertical = match vertical.or(element.attr("valign")) {
            Some("middle" | "center") => CellVertical::Center,
            Some("bottom") => CellVertical::Bottom,
            _ => CellVertical::Top,
        };
        context.look.chr.highlight = None;
        context.look.chr.position = None;
        let outer = std::mem::take(&mut self.blocks);
        self.template = Template::default();
        self.template.props.alignment = context.look.para.alignment;
        self.children(element, &context, depth + 1);
        self.flush();
        cell.blocks = std::mem::replace(&mut self.blocks, outer);
        let span = |name| number_attribute(element, name).unwrap_or(1).clamp(1, 10_000);
        (cell, span("colspan"), span("rowspan"))
    }

    pub(super) fn list(&mut self, element: ElementRef<'a>, context: &Context, depth: usize) {
        self.flush();
        let ordered = element.value().name() == "ol";
        let level = self.lists.len().min(8) as u8;
        let id = match self.lists.last() {
            Some(&id) => id,
            None => build::add_list(&mut self.doc, if ordered { ListDef::numbers() } else { ListDef::bullets() }),
        };
        let kind = element.attr("type").map(str::to_owned).or_else(|| {
            let own = context.look.list_type.clone();
            own.or_else(|| element.child_elements().find_map(|li| self.look(li, &context.look).list_type))
        });
        let start = element.attr("start").and_then(|s| s.trim().parse::<u32>().ok());
        build::set_level(&mut self.doc, id, level, |l| {
            let template = format!("%{}.", level + 1);
            let number = |format| Marker::Number { format, template: template.clone() };
            l.marker = match kind.as_deref() {
                Some("a" | "lower-alpha" | "lower-latin") => number(NumberFormat::LowerLetter),
                Some("A" | "upper-alpha" | "upper-latin") => number(NumberFormat::UpperLetter),
                Some("i" | "lower-roman") => number(NumberFormat::LowerRoman),
                Some("I" | "upper-roman") => number(NumberFormat::UpperRoman),
                Some("1" | "decimal") => number(NumberFormat::Decimal),
                Some("none") => Marker::None,
                Some(quoted) if quoted.starts_with(['"', '\'']) => {
                    Marker::Bullet(quoted.trim_matches(['"', '\'']).chars().take(4).collect())
                }
                Some("circle") => Marker::Bullet("◦".into()),
                Some("square") => Marker::Bullet("▪".into()),
                Some("disc") => Marker::Bullet("•".into()),
                _ => match (&l.marker, ordered) {
                    (Marker::Number { .. }, true) | (Marker::Bullet(_), false) => return l.start = start.unwrap_or(l.start),
                    (_, true) => number(NumberFormat::Decimal),
                    (_, false) => Marker::Bullet("•".into()),
                },
            };
            l.start = start.unwrap_or(1);
        });
        self.lists.push(id);
        let saved = self.template.list.take();
        self.children(element, context, depth);
        self.flush();
        self.template.list = saved;
        self.lists.pop();
    }

    pub(super) fn item(&mut self, element: ElementRef<'a>, context: &Context, depth: usize) {
        self.flush();
        let saved = self.template.clone();
        if let Some(&list) = self.lists.last() {
            let aria = number_attribute(element, "aria-level").map(|l| l.clamp(1, 9) - 1);
            let level = aria.unwrap_or(self.lists.len().saturating_sub(1)).min(8) as u8;
            let start = self.doc.lists.get(&list).and_then(|d| d.levels.get(usize::from(level))).map(|l| l.start);
            // A value that only repeats the start of a new list restarts nothing.
            let first = element.prev_siblings().all(|s| ElementRef::wrap(s).is_none());
            let restart = element.attr("value").and_then(|v| v.trim().parse().ok()).filter(|&v| !(first && start == Some(v)));
            self.template.list = Some(ListRef { list, level, restart });
            self.template.style = "ListParagraph".into();
        }
        if let Some(style) = element.attr("data-rt-style") {
            self.template.style = style.into();
        }
        self.template.props.alignment = context.look.para.alignment;
        let before = self.count;
        self.children(element, context, depth);
        if self.count == before && self.template.list.is_some() {
            self.open(context);
        }
        self.flush();
        self.template = saved;
    }

    /// A Word paragraph numbered by `mso-list`: its hidden marker text says what kind of list it is.
    pub(super) fn word_list(&mut self, element: ElementRef<'a>, number: u32, level: u8) {
        let marker: String = element
            .descendent_elements()
            .find(|e| {
                e.attr("style").is_some_and(|s| css::declarations(s).any(|d| d.0 == "mso-list" && d.1.eq_ignore_ascii_case("ignore")))
            })
            .map(|e| e.text().collect())
            .unwrap_or_default();
        let marker = marker.split(['\u{a0}', ' ']).find(|s| !s.trim().is_empty()).unwrap_or_default();
        let (marker, start) = build::marker_from_text(marker, level);
        let doc = &mut self.doc;
        let mut new = false;
        let list = *self.word_lists.entry(number).or_insert_with(|| {
            new = true;
            build::add_list(doc, ListDef::numbers())
        });
        let first = new || self.doc.lists.get(&list).and_then(|d| d.levels.get(usize::from(level))).is_some_and(|l| l.gap.0 == 0);
        if first {
            build::set_level(&mut self.doc, list, level, |l| {
                (l.marker, l.start) = (marker, start);
                // Marks the level as described by the page.
                l.gap = Length(1);
            });
        }
        self.template.list = Some(ListRef { list, level, restart: None });
        self.template.style = "ListParagraph".into();
        (self.template.props.indent_start, self.template.props.indent_first) = (None, None);
    }
}
