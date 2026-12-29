//! `w:sectPr`: page geometry, columns, headers and footers.

use super::props::border;
use super::{Reader, alternate};
use crate::names::{NUMBER_FORMATS, SECTION_STARTS, variant};
use crate::values::{int, on, twips};
use crate::xml::Element;
use rt_core::{Insets, Length, NodeId, Result, Size};
use rt_document::{Block, Columns, LineNumbering, PageBorders, PageSetup, Restart, Section, SectionStart};
use std::sync::Arc;

fn length(e: &Element, key: &str) -> Option<Length> {
    e.attr(key).and_then(twips)
}

fn page_size(e: &Element, page: &mut PageSetup) {
    let side = |key, old: Length| length(e, key).filter(|l| l.0 > 0).unwrap_or(old);
    page.size = Size::new(side("w:w", page.size.width), side("w:h", page.size.height));
}

fn page_margins(e: &Element, page: &mut PageSetup) {
    // A negative margin lets the text overlap the header: only its size matters here.
    let side = |key, old: Length| length(e, key).map_or(old, Length::abs);
    page.margins.top = side("w:top", page.margins.top);
    page.margins.bottom = side("w:bottom", page.margins.bottom);
    page.margins.left = side("w:left", length(e, "w:start").unwrap_or(page.margins.left));
    page.margins.right = side("w:right", length(e, "w:end").unwrap_or(page.margins.right));
    page.header_distance = side("w:header", page.header_distance);
    page.footer_distance = side("w:footer", page.footer_distance);
    page.gutter = side("w:gutter", page.gutter);
}

fn columns(e: &Element, separator: bool) -> Columns {
    let mut out = Columns { gap: Length::twips(720), ..Columns::default() };
    let widths: Vec<(Length, Length)> = e
        .elements()
        .filter(|c| c.name == "w:col")
        .take(45)
        .map(|c| (length(c, "w:w").unwrap_or_default(), length(c, "w:space").unwrap_or_default()))
        .collect();
    out.count = e.attr("w:num").and_then(int).map_or(1, |v| v.clamp(1, 45) as u8);
    // The gap of a single column means nothing.
    if out.count > 1 || e.attr("w:equalWidth").is_some() {
        out.gap = length(e, "w:space").unwrap_or(Length::twips(720));
    }
    if e.attr("w:equalWidth").is_some_and(|v| !on(Some(v))) && !widths.is_empty() {
        out.count = widths.len() as u8;
        out.widths = widths;
    }
    if separator {
        let line = Element::new("w:sep").with("w:val", "single").with("w:sz", 4);
        out.separator = Some(border(&line, &Default::default()));
    }
    out
}

/// What Word assumes for a section that says nothing: US Letter and one inch margins.
fn word_page() -> PageSetup {
    let (inch, half) = (Length::twips(1440), Length::twips(720));
    PageSetup {
        size: Size::new(Length::twips(12_240), Length::twips(15_840)),
        margins: Insets::all(inch),
        header_distance: half,
        footer_distance: half,
        columns: Columns { gap: half, ..Columns::default() },
        ..PageSetup::default()
    }
}

fn line_numbering(e: &Element) -> Option<LineNumbering> {
    let every = e.attr("w:countBy").and_then(int).filter(|v| *v > 0)?.min(10_000) as u32;
    Some(LineNumbering {
        every,
        start: e.attr("w:start").and_then(int).map_or(1, |v| v.clamp(0, 1_000_000) as u32 + 1),
        distance: length(e, "w:distance").unwrap_or_default(),
        restart: match e.attr("w:restart") {
            Some("newSection") => Restart::EachSection,
            Some("continuous") => Restart::Never,
            _ => Restart::EachPage,
        },
    })
}

impl Reader<'_> {
    fn page_borders(&mut self, e: &Element) -> PageBorders {
        let side = |name| e.child(name).map(|b| border(b, &self.theme));
        PageBorders {
            top: side("w:top"),
            right: side("w:right"),
            bottom: side("w:bottom"),
            left: side("w:left"),
            from_text: e.attr("w:offsetFrom") != Some("page"),
        }
    }

    /// The blocks of a header or footer part.
    fn header_part(&mut self, reference: &Element) -> Result<Option<Vec<Arc<Block>>>> {
        let target = reference.attr("r:id").and_then(|id| self.rels.get(id)).map(|r| r.target.clone());
        let Some(name) = target else { return Ok(None) };
        let Some(root) = self.part(&name)? else { return Ok(None) };
        let root = match root.child("mc:AlternateContent").and_then(alternate) {
            Some(branch) if root.child("w:p").is_none() => branch.clone(),
            _ => root,
        };
        self.inside(Some(&name), &root, |r| r.container(&root)).map(Some)
    }

    fn header_reference(&mut self, e: &Element, page: &mut PageSetup) -> Result<()> {
        let blocks = self.header_part(e)?;
        let target = if e.name == "w:headerReference" { &mut page.header } else { &mut page.footer };
        match e.attr("w:type") {
            Some("first") => target.first = blocks,
            Some("even") => target.even = blocks,
            _ => target.default = blocks,
        }
        Ok(())
    }

    pub(super) fn section(&mut self, properties: Option<&Element>, blocks: Vec<Arc<Block>>) -> Result<Section> {
        let mut section = Section { id: NodeId::new(), start: SectionStart::NewPage, page: word_page(), blocks };
        let page = &mut section.page;
        for e in properties.into_iter().flat_map(Element::elements) {
            match e.name.as_str() {
                "w:type" => section.start = e.val().and_then(|v| variant(SECTION_STARTS, v)).unwrap_or(SectionStart::NewPage),
                "w:pgSz" => page_size(e, page),
                "w:pgMar" => page_margins(e, page),
                "w:titlePg" => page.first_page_differs = on(e.val()),
                "w:cols" => {
                    page.columns = columns(e, e.attr("w:sep").is_some_and(|v| on(Some(v))));
                }
                "w:pgBorders" => page.borders = Some(self.page_borders(e)),
                "w:pgNumType" => {
                    page.number_format = e.attr("w:fmt").and_then(|v| variant(NUMBER_FORMATS, v)).unwrap_or(page.number_format);
                    page.number_start = e.attr("w:start").and_then(int).map(|v| v.clamp(0, 1_000_000) as u32);
                }
                "w:lnNumType" => page.line_numbering = line_numbering(e),
                "w:headerReference" | "w:footerReference" => self.header_reference(e, page)?,
                "w:textDirection" if e.val().is_some_and(|v| v != "lrTb") => {
                    self.losses.insert("section text direction".into());
                }
                "w:vAlign" => {
                    self.losses.insert(format!("section property {}", e.name));
                }
                _ => {}
            }
        }
        Ok(section)
    }
}
