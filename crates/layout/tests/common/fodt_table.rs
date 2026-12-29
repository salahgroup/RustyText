//! Tables of the test writer.

use super::fodt::{Writer, border, pt};
use rt_core::Length;
use rt_document::*;
use std::fmt::Write;

impl Writer {
    pub(super) fn table(&mut self, doc: &Document, t: &Table, extra: &str) -> String {
        let name = self.name("Tab");
        let width: Length = t.grid.iter().copied().sum();
        let _ = write!(
            self.styles,
            r#"<style:style style:name="{name}" style:family="table" {extra}><style:table-properties style:width="{}" table:align="left" table:border-model="collapsing"/></style:style>"#,
            pt(width)
        );
        let mut out = format!(r#"<table:table table:name="{name}" table:style-name="{name}">"#);
        for w in &t.grid {
            let column = self.name("Col");
            let _ = write!(
                self.styles,
                r#"<style:style style:name="{column}" style:family="table-column"><style:table-column-properties style:column-width="{}"/></style:style>"#,
                pt(*w)
            );
            let _ = write!(out, r#"<table:table-column table:style-name="{column}"/>"#);
        }
        let headers = t.rows.iter().take_while(|r| r.header).count();
        for (r, row) in t.rows.iter().enumerate() {
            if r == 0 && headers > 0 {
                out.push_str("<table:table-header-rows>");
            }
            let style = self.name("Row");
            let height = row.height.map_or_else(String::new, |h| {
                let key = if row.exact { "style:row-height" } else { "style:min-row-height" };
                format!(r#" {key}="{}""#, pt(h))
            });
            let split = if row.cant_split { "always" } else { "auto" };
            let _ = write!(
                self.styles,
                r#"<style:style style:name="{style}" style:family="table-row"><style:table-row-properties fo:keep-together="{split}"{height}/></style:style>"#
            );
            let _ = write!(out, r#"<table:table-row table:style-name="{style}">"#);
            for (c, cell) in row.cells.iter().enumerate() {
                if cell.merge == CellMerge::Continue {
                    out.push_str(&"<table:covered-table-cell/>".repeat(usize::from(cell.span)));
                    continue;
                }
                let style = self.name("Cell");
                let pad = cell.padding.or(t.props.padding).unwrap_or(rt_core::Insets {
                    left: Length::twips(108),
                    right: Length::twips(108),
                    ..rt_core::Insets::default()
                });
                let b = t.props.borders;
                let top = cell.borders.top.or(if r == 0 { b.top } else { b.inside_horizontal });
                let bottom = cell.borders.bottom.or(if r + 1 == t.rows.len() { b.bottom } else { b.inside_horizontal });
                let left = cell.borders.start.or(if c == 0 { b.start } else { b.inside_vertical });
                let right = cell.borders.end.or(if c + 1 == row.cells.len() { b.end } else { b.inside_vertical });
                let align = match cell.vertical {
                    CellVertical::Top => "top",
                    CellVertical::Center => "middle",
                    CellVertical::Bottom => "bottom",
                };
                let fill =
                    cell.shading.and_then(|s| s.fill).map_or_else(String::new, |c| format!(r##" fo:background-color="#{}""##, c.to_hex()));
                let _ = write!(
                    self.styles,
                    r#"<style:style style:name="{style}" style:family="table-cell"><style:table-cell-properties fo:padding-left="{}" fo:padding-right="{}" fo:padding-top="{}" fo:padding-bottom="{}" fo:border-top="{}" fo:border-bottom="{}" fo:border-left="{}" fo:border-right="{}" style:vertical-align="{align}"{fill}/></style:style>"#,
                    pt(pad.left),
                    pt(pad.right),
                    pt(pad.top),
                    pt(pad.bottom),
                    border(top),
                    border(bottom),
                    border(left),
                    border(right)
                );
                let at: usize = row.cells.iter().take(c).map(|c| usize::from(c.span)).sum();
                let merged = if cell.merge == CellMerge::Start {
                    1 + t
                        .rows
                        .iter()
                        .skip(r + 1)
                        .take_while(|row| {
                            let mut x = 0;
                            row.cells.iter().any(|c| {
                                let here = x == at && c.merge == CellMerge::Continue;
                                x += usize::from(c.span);
                                here
                            })
                        })
                        .count()
                } else {
                    1
                };
                let _ = write!(
                    out,
                    r#"<table:table-cell table:style-name="{style}" table:number-columns-spanned="{}" table:number-rows-spanned="{merged}">{}</table:table-cell>"#,
                    cell.span,
                    self.blocks(doc, &cell.blocks, None)
                );
                out.push_str(&"<table:covered-table-cell/>".repeat(usize::from(cell.span) - 1));
            }
            out.push_str("</table:table-row>");
            if headers > 0 && r + 1 == headers {
                out.push_str("</table:table-header-rows>");
            }
        }
        out.push_str("</table:table>");
        out
    }
}
