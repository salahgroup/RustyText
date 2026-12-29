//! `w:sectPr` and the header and footer parts.

use super::props::{border, flag, val};
use super::{OFFICE, Writer};
use crate::names::{NUMBER_FORMATS, SECTION_STARTS, name};
use crate::xml::Element;
use rt_core::Result;
use rt_document::{Block, NumberFormat, PageSetup, Restart, Section, SectionStart};
use std::sync::Arc;

const HEADER_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml";
const FOOTER_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml";

fn page_size(page: &PageSetup) -> Element {
    let e = Element::new("w:pgSz").with("w:w", page.size.width.to_twips()).with("w:h", page.size.height.to_twips());
    if page.size.width > page.size.height { e.with("w:orient", "landscape") } else { e }
}

fn page_margins(page: &PageSetup) -> Element {
    let m = &page.margins;
    let mut e = Element::new("w:pgMar");
    for (key, value) in [
        ("w:top", m.top),
        ("w:right", m.right),
        ("w:bottom", m.bottom),
        ("w:left", m.left),
        ("w:header", page.header_distance),
        ("w:footer", page.footer_distance),
        ("w:gutter", page.gutter),
    ] {
        e = e.with(key, value.to_twips().max(0));
    }
    e
}

fn columns(page: &PageSetup) -> Element {
    let c = &page.columns;
    let mut e = Element::new("w:cols");
    if c.count > 1 {
        e = e.with("w:num", c.count);
    }
    if c.separator.is_some() {
        e = e.with("w:sep", 1);
    }
    if c.count > 1 {
        e = e.with("w:space", c.gap.to_twips().max(0));
    }
    if !c.widths.is_empty() {
        e = e.with("w:equalWidth", 0);
        for (width, space) in &c.widths {
            e.push(Element::new("w:col").with("w:w", width.to_twips().max(0)).with("w:space", space.to_twips().max(0)));
        }
    }
    e
}

/// The elements after the header references, in schema order.
fn geometry(section: &Section, out: &mut Element) {
    let page = &section.page;
    if section.start != SectionStart::NewPage {
        out.push(val("w:type", name(SECTION_STARTS, &section.start).unwrap_or("nextPage")));
    }
    out.push(page_size(page));
    out.push(page_margins(page));
    if let Some(borders) = &page.borders {
        let mut e = Element::new("w:pgBorders").with("w:offsetFrom", if borders.from_text { "text" } else { "page" });
        for (side, value) in [("w:top", borders.top), ("w:left", borders.left), ("w:bottom", borders.bottom), ("w:right", borders.right)] {
            if let Some(value) = value {
                e.push(border(side, &value));
            }
        }
        out.push(e);
    }
    if let Some(lines) = &page.line_numbering {
        let restart = match lines.restart {
            Restart::Never => "continuous",
            Restart::EachSection => "newSection",
            Restart::EachPage => "newPage",
        };
        out.push(
            Element::new("w:lnNumType")
                .with("w:countBy", lines.every)
                .with("w:start", lines.start.saturating_sub(1))
                .with("w:distance", lines.distance.to_twips().max(0))
                .with("w:restart", restart),
        );
    }
    let mut numbers = Element::new("w:pgNumType");
    if page.number_format != NumberFormat::Decimal {
        numbers = numbers.with("w:fmt", name(NUMBER_FORMATS, &page.number_format).unwrap_or("decimal"));
    }
    if let Some(start) = page.number_start {
        numbers = numbers.with("w:start", start);
    }
    out.push_used(numbers);
    out.push(columns(page));
    if page.first_page_differs {
        out.push(flag("w:titlePg", true));
    }
}

impl Writer<'_> {
    /// Writes a header or footer part and gives its relationship identifier.
    fn header_part(&mut self, kind: &str, blocks: &[Arc<Block>]) -> Result<String> {
        let (root, content_type) = match kind {
            "header" => ("w:hdr", HEADER_TYPE),
            _ => ("w:ftr", FOOTER_TYPE),
        };
        self.headers += 1;
        let part = format!("word/{kind}{}.xml", self.headers);
        self.part(&part, content_type, |w| {
            let mut e = Element::new(root);
            w.blocks(blocks, None)?.into_iter().for_each(|b| e.push(b));
            if e.children.is_empty() {
                e.push(Element::new("w:p"));
            }
            Ok(e)
        })?;
        Ok(self.relate(&format!("{OFFICE}{kind}"), &part, false))
    }

    pub(super) fn section_properties(&mut self, section: &Section) -> Result<Element> {
        let mut out = Element::new("w:sectPr");
        for (kind, set) in [("header", &section.page.header), ("footer", &section.page.footer)] {
            for (variant, blocks) in [("even", &set.even), ("default", &set.default), ("first", &set.first)] {
                let Some(blocks) = blocks else { continue };
                let id = self.header_part(kind, blocks)?;
                out.push(Element::new(format!("w:{kind}Reference")).with("w:type", variant).with("r:id", id));
            }
        }
        geometry(section, &mut out);
        Ok(out)
    }
}
