//! Paragraphs, lists and tables.

use super::{Writer, css, escape};
use crate::build::MAX_TABLE_DEPTH;
use crate::walk;
use rt_document::{Block, Cell, CellMerge, CellVertical, Marker, NumberFormat, Paragraph, Table};
use std::fmt::Write;
use std::sync::Arc;

/// The list elements open around the current paragraph.
#[derive(Default)]
struct Lists {
    /// Tag and list of each level.
    open: Vec<(&'static str, rt_document::ListId)>,
    /// Whether the innermost level has an `li` to close.
    items: Vec<bool>,
}

impl Lists {
    fn close_to(&mut self, out: &mut String, depth: usize) {
        while self.open.len() > depth {
            if self.items.pop() == Some(true) {
                out.push_str("</li>\n");
            }
            if let Some((tag, _)) = self.open.pop() {
                let _ = writeln!(out, "</{tag}>");
            }
        }
    }
}

impl<'a> Writer<'a> {
    pub(super) fn blocks(&mut self, blocks: &[&'a Arc<Block>], depth: usize) {
        let mut lists = Lists::default();
        for block in blocks {
            match &***block {
                Block::Paragraph(p) => self.paragraph(p, &mut lists),
                Block::Table(t) => {
                    lists.close_to(&mut self.out, 0);
                    if depth <= MAX_TABLE_DEPTH {
                        self.table(t, depth)
                    }
                }
            }
            let frames = std::mem::take(&mut self.frames);
            if depth <= MAX_TABLE_DEPTH {
                for frame in frames {
                    lists.close_to(&mut self.out, 0);
                    self.out.push_str("<div>\n");
                    self.blocks(&frame.iter().collect::<Vec<_>>(), depth + 1);
                    self.out.push_str("</div>\n");
                }
            }
        }
        lists.close_to(&mut self.out, 0);
    }

    fn paragraph(&mut self, p: &'a Paragraph, lists: &mut Lists) {
        let heading = p.style.0.strip_prefix("Heading").and_then(|l| l.parse::<u8>().ok()).filter(|l| (1..=6).contains(l));
        let label = self.numbering.label(self.doc, p);
        let (tag, default_style) = match heading {
            Some(level) => (format!("h{level}"), p.style.0.clone()),
            None => ("p".into(), "Normal".into()),
        };
        let Some((_, level, number)) = label else {
            lists.close_to(&mut self.out, 0);
            let attributes = self.attributes(p, &default_style);
            let _ = write!(self.out, "<{tag}{attributes}>");
            self.content(p);
            let _ = writeln!(self.out, "</{tag}>");
            return;
        };
        self.open_item(p, lists, usize::from(level), number);
        // LibreOffice ignores `start` on the list but follows `value` on its first item.
        let first = self.out.trim_end().ends_with('>')
            && self.out.trim_end().rsplit('<').next().is_some_and(|t| t.starts_with("ol ") && t.contains("start="));
        let value = if first { format!(" value=\"{number}\"") } else { String::new() };
        if heading.is_some() {
            let attributes = self.attributes(p, &default_style);
            let _ = write!(self.out, "<li{value}><{tag}{attributes}>");
            self.content(p);
            let _ = write!(self.out, "</{tag}>");
        } else {
            let attributes = self.attributes(p, "ListParagraph");
            let _ = write!(self.out, "<li{value}{attributes}>");
            self.content(p);
        }
    }

    /// Opens and closes list elements until an `li` can be written at `level`.
    fn open_item(&mut self, p: &Paragraph, lists: &mut Lists, level: usize, number: u32) {
        let Some(list) = self.doc.list_of(p) else { return };
        lists.close_to(&mut self.out, level + 1);
        if lists.open.get(level).is_some_and(|(_, id)| *id != list.list) || (lists.open.len() > level && list.restart.is_some()) {
            lists.close_to(&mut self.out, level);
        }
        if lists.open.len() == level + 1 {
            if lists.items.last() == Some(&true) {
                self.out.push_str("</li>\n");
            }
        } else {
            while lists.open.len() <= level {
                let at = lists.open.len();
                if at > 0 && lists.items.last() == Some(&false) {
                    self.out.push_str("<li style=\"list-style-type:none\">");
                    if let Some(open) = lists.items.last_mut() {
                        *open = true;
                    }
                }
                let (tag, attributes) = self.list_tag(list.list, at, if at == level { number } else { 1 });
                let _ = writeln!(self.out, "<{tag}{attributes}>");
                lists.open.push((tag, list.list));
                lists.items.push(false);
            }
        }
        if let Some(open) = lists.items.last_mut() {
            *open = true;
        }
    }

    fn list_tag(&self, list: rt_document::ListId, level: usize, number: u32) -> (&'static str, String) {
        let marker = self.doc.lists.get(&list).and_then(|d| d.levels.get(level)).map(|l| &l.marker);
        match marker {
            Some(Marker::Number { format, .. }) => {
                let kind = match format {
                    NumberFormat::LowerLetter => " type=\"a\"",
                    NumberFormat::UpperLetter => " type=\"A\"",
                    NumberFormat::LowerRoman => " type=\"i\"",
                    NumberFormat::UpperRoman => " type=\"I\"",
                    _ => " type=\"1\"",
                };
                let start = if number == 1 { String::new() } else { format!(" start=\"{number}\"") };
                ("ol", format!("{kind}{start}"))
            }
            Some(Marker::Bullet(b)) => {
                let kind = match b.as_str() {
                    "•" => "disc".to_owned(),
                    "◦" => "circle".to_owned(),
                    "▪" => "square".to_owned(),
                    other => format!("'{}'", escape(&other.replace(['\'', ';', ' '], ""))),
                };
                ("ul", format!(" style=\"list-style-type:{kind}\""))
            }
            _ => ("ul", " style=\"list-style-type:none\"".into()),
        }
    }

    fn table(&mut self, table: &'a Table, depth: usize) {
        // LibreOffice reads the `width` attributes, browsers the style.
        let total: rt_core::Length = table.grid.iter().copied().sum();
        let _ = write!(self.out, "<table width=\"{}\">\n<colgroup>", total.to_px().round());
        for width in table.grid.iter().take(crate::build::MAX_COLUMNS) {
            let _ = write!(self.out, "<col width=\"{}\" style=\"width:{}\">", width.to_px().round(), css::points(*width));
        }
        self.out.push_str("</colgroup>\n");
        let headers = table.rows.iter().take_while(|r| r.header).count();
        if headers > 0 {
            self.out.push_str("<thead>\n");
        }
        for (r, row) in table.rows.iter().enumerate() {
            if r == headers {
                self.out.push_str(if headers > 0 { "</thead>\n<tbody>\n" } else { "<tbody>\n" });
            }
            match row.height {
                Some(height) => {
                    let _ = writeln!(self.out, "<tr style=\"height:{}\">", css::points(height));
                }
                None => self.out.push_str("<tr>\n"),
            }
            let mut column = 0;
            for cell in &row.cells {
                if cell.merge != CellMerge::Continue {
                    let rows = if cell.merge == CellMerge::Start { walk::row_span(table, r, column) } else { 1 };
                    let edges = [r == 0, r + rows >= table.rows.len(), column == 0, column + usize::from(cell.span) >= table.grid.len()];
                    self.cell(table, cell, (rows, column), edges, depth);
                }
                column += usize::from(cell.span);
            }
            self.out.push_str("</tr>\n");
        }
        self.out.push_str(if headers >= table.rows.len() && headers > 0 { "</thead>\n</table>\n" } else { "</tbody>\n</table>\n" });
    }

    /// `edges` tells whether the cell touches the top, bottom, start and end of the table.
    fn cell(&mut self, table: &Table, cell: &'a Cell, (rows, column): (usize, usize), edges: [bool; 4], depth: usize) {
        let mut attributes = String::new();
        if cell.span > 1 {
            let _ = write!(attributes, " colspan=\"{}\"", cell.span);
        }
        if rows > 1 {
            let _ = write!(attributes, " rowspan=\"{rows}\"");
        }
        let outer = &table.props.borders;
        let pick = |own: Option<rt_document::Border>, edge: bool, outside, inside| own.or(if edge { outside } else { inside });
        let sides = [
            ("top", pick(cell.borders.top, edges[0], outer.top, outer.inside_horizontal)),
            ("bottom", pick(cell.borders.bottom, edges[1], outer.bottom, outer.inside_horizontal)),
            ("left", pick(cell.borders.start, edges[2], outer.start, outer.inside_vertical)),
            ("right", pick(cell.borders.end, edges[3], outer.end, outer.inside_vertical)),
        ];
        let width: rt_core::Length = table.grid.iter().skip(column).take(cell.span.into()).copied().sum();
        let _ = write!(attributes, " width=\"{}\"", width.to_px().round());
        let mut rules: Vec<String> =
            sides.into_iter().filter_map(|(side, line)| css::border(line).map(|b| format!("border-{side}:{b}"))).collect();
        if let Some(fill) = cell.shading.and_then(|s| s.fill).or(table.props.shading.fill) {
            rules.push(format!("background-color:{}", css::hex(fill)));
        }
        match cell.vertical {
            CellVertical::Top => {}
            CellVertical::Center => rules.push("vertical-align:middle".into()),
            CellVertical::Bottom => rules.push("vertical-align:bottom".into()),
        }
        if !rules.is_empty() {
            let _ = write!(attributes, " style=\"{}\"", rules.join(";"));
        }
        let _ = writeln!(self.out, "<td{attributes}>");
        self.blocks(&cell.blocks.iter().collect::<Vec<_>>(), depth + 1);
        self.out.push_str("</td>\n");
    }
}
