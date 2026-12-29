//! Master pages, page layouts, columns, and the cutting of the body into sections.

use super::{Automatic, Reader, Sink, close};
use crate::common::borders;
use crate::common::units::{parse_length, parse_percent};
use crate::common::xml::Element;
use rt_core::{Color, Error, Insets, Length, Result, Size};
use rt_document::{
    Block, Border, Columns, HeaderFooter, LineNumbering, NumberFormat, PageBorders, PageSetup, Restart, Section, SectionStart,
};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Pages {
    masters: HashMap<String, Element>,
    /// Automatic styles of `styles.xml`, in force inside headers and footers.
    auto: Automatic,
    pub date_styles: HashMap<String, String>,
    pub graphics: HashMap<String, Element>,
    /// Mean colour of each gradient, which the model cannot draw.
    pub gradients: HashMap<String, Color>,
    /// Header and footer of each master page, read once.
    parsed: HashMap<String, (HeaderFooter, HeaderFooter)>,
    line_numbering: Option<LineNumbering>,
}

impl Pages {
    pub fn load(&mut self, root: &Element, auto: Automatic) {
        for e in root.child("office:master-styles").into_iter().flat_map(Element::elements) {
            if let (true, Some(name)) = (e.name == "style:master-page", e.attr("style:name")) {
                self.masters.insert(name.into(), e.clone());
            }
        }
        for e in root.child("office:styles").into_iter().flat_map(Element::elements) {
            if let ("draw:gradient", Some(name), Some(mean)) = (e.name.as_str(), e.attr("draw:name"), mean_colour(e)) {
                self.gradients.insert(name.into(), mean);
            }
            if let (Some("graphic"), Some(name)) = (e.attr("style:family"), e.attr("style:name")) {
                self.graphics.insert(name.into(), e.clone());
            }
            if e.name == "text:linenumbering-configuration" && e.attr("text:number-lines") != Some("false") {
                self.line_numbering = Some(LineNumbering {
                    every: e.attr("text:increment").and_then(|v| v.parse().ok()).unwrap_or(1),
                    start: e.attr("rt:start").and_then(|v| v.parse().ok()).unwrap_or(1),
                    distance: e.attr("text:offset").and_then(parse_length).unwrap_or_default(),
                    restart: match (e.attr("rt:restart"), e.attr("text:restart-on-page")) {
                        (Some("section"), _) => Restart::EachSection,
                        (_, Some("true")) => Restart::EachPage,
                        _ => Restart::Never,
                    },
                });
            }
        }
        self.auto = auto;
    }
}

/// A section being collected.
pub(super) struct Draft {
    master: String,
    start: SectionStart,
    number_start: Option<u32>,
    /// Columns of a `text:section`, replacing those of the page.
    columns: Option<Columns>,
    blocks: Vec<Arc<Block>>,
}

pub(super) struct Builder {
    pub drafts: Vec<Draft>,
    current: Draft,
}

impl Builder {
    pub fn new(master: String) -> Self {
        let current = Draft { master, start: SectionStart::NewPage, number_start: None, columns: None, blocks: Vec::new() };
        Self { drafts: Vec::new(), current }
    }

    pub fn len(&self) -> usize {
        self.drafts.len()
    }

    /// Ends the current section with `blocks`; an empty one is kept only if it is the only one.
    pub fn cut(&mut self, mut blocks: Vec<Arc<Block>>) {
        if blocks.is_empty() && !self.drafts.is_empty() {
            return;
        }
        close(&mut blocks);
        let next = Draft {
            master: self.current.master.clone(),
            start: SectionStart::Continuous,
            number_start: None,
            columns: None,
            blocks: Vec::new(),
        };
        let mut done = std::mem::replace(&mut self.current, next);
        done.blocks = blocks;
        self.drafts.push(done);
    }
}

fn length(e: Option<&Element>, name: &str) -> Option<Length> {
    e.and_then(|e| e.attr(name)).and_then(parse_length)
}

pub(super) fn columns(e: &Element, text_width: Length) -> Columns {
    let count = e.attr("fo:column-count").and_then(|v| v.parse::<u8>().ok()).unwrap_or(1).clamp(1, 45);
    let mut out = Columns { count, gap: length(Some(e), "fo:column-gap").unwrap_or_default(), ..Columns::default() };
    let parts: Vec<&Element> = e.elements().filter(|c| c.name == "style:column").take(45).collect();
    if let Some(line) = e.child("style:column-sep") {
        out.separator = Some(Border {
            style: rt_document::BorderStyle::Single,
            width: length(Some(line), "style:width").unwrap_or_default(),
            color: line.attr("style:color").and_then(Color::from_hex),
            padding: Length::ZERO,
        });
    }
    // With a gap the columns are equal; without one, each says its share.
    if e.attr("fo:column-gap").is_none() && !parts.is_empty() {
        let share = |c: &Element| c.attr("style:rel-width").and_then(|w| w.trim_end_matches('*').parse::<f64>().ok()).unwrap_or(0.0);
        let total: f64 = parts.iter().map(|c| share(c)).sum::<f64>().max(1.0);
        let indent = |i: usize, name: &str| length(parts.get(i).copied(), name).unwrap_or_default();
        for (i, part) in parts.iter().enumerate() {
            let exact = |name: &str| part.attr(name).and_then(|v| v.parse().ok()).map(Length);
            let gap = indent(i, "fo:end-indent") + indent(i + 1, "fo:start-indent");
            let width = text_width.scale((share(part) / total).clamp(0.0, 1.0)) - indent(i, "fo:start-indent") - indent(i, "fo:end-indent");
            out.widths.push((exact("rt:width").unwrap_or(width), exact("rt:gap").unwrap_or(gap)));
        }
        out.gap = out.widths.first().map_or(Length::ZERO, |w| w.1);
        let equal = out.widths.windows(2).all(|w| matches!(w, [a, b] if (a.0 - b.0).abs() < Length::pt(0.5)));
        if equal && parts.iter().all(|c| c.attr("rt:width").is_none()) {
            out.widths.clear()
        }
    }
    out
}

fn page_borders(p: &Element) -> Option<PageBorders> {
    if !borders::has_borders(p) {
        return None;
    }
    let [top, right, bottom, left] = borders::SIDES.map(|s| borders::read(p, s));
    let any = top.is_some() || right.is_some() || bottom.is_some() || left.is_some() || p.attr("rt:from-text").is_some();
    any.then(|| PageBorders { top, right, bottom, left, from_text: p.attr("rt:from-text") != Some("false") })
}

/// Page setup of a layout; `header` and `footer` tell whether the master page shows them.
fn setup(layout: &Element, header: bool, footer: bool) -> PageSetup {
    let p = layout.child("style:page-layout-properties");
    let default = PageSetup::default();
    // A layout that says nothing gets the margins of LibreOffice.
    let usual = if p.is_some() { Length::ZERO } else { Length::cm(2.0) };
    let margin = |side: &str| length(p, &format!("fo:margin-{side}")).or_else(|| length(p, "fo:margin")).unwrap_or(usual);
    let size =
        Size::new(length(p, "fo:page-width").unwrap_or(default.size.width), length(p, "fo:page-height").unwrap_or(default.size.height));
    let mut page = PageSetup {
        size,
        margins: Insets { top: margin("top"), right: margin("right"), bottom: margin("bottom"), left: margin("left") },
        gutter: length(p, "loext:margin-gutter").or_else(|| length(p, "fo:margin-gutter")).unwrap_or_default(),
        number_format: p.and_then(|p| p.attr("style:num-format")).map_or(NumberFormat::Decimal, |f| super::lists::number_format(Some(f))),
        background: p.and_then(|p| p.attr("fo:background-color").or_else(|| p.attr("draw:fill-color"))).and_then(Color::from_hex),
        borders: p.and_then(page_borders),
        ..default
    };
    let exact = |name: &str| p.and_then(|p| p.attr(name)).and_then(|v| v.parse().ok()).map(Length);
    // Headers and footers take their room between the margin of the file and the text.
    let room = |name: &str| {
        let style = layout.child(name).and_then(|s| s.child("style:header-footer-properties"));
        length(style, "fo:min-height").or_else(|| length(style, "svg:height")).unwrap_or_default()
    };
    page.header_distance = exact("rt:header-distance").unwrap_or(page.header_distance);
    page.footer_distance = exact("rt:footer-distance").unwrap_or(page.footer_distance);
    if header {
        page.header_distance = exact("rt:header-distance").unwrap_or(page.margins.top);
        page.margins.top = exact("rt:margin-top").unwrap_or(page.margins.top + room("style:header-style"));
    }
    if footer {
        page.footer_distance = exact("rt:footer-distance").unwrap_or(page.margins.bottom);
        page.margins.bottom = exact("rt:margin-bottom").unwrap_or(page.margins.bottom + room("style:footer-style"));
    }
    if let Some(c) = p.and_then(|p| p.child("style:columns")) {
        page.columns = columns(c, page.text_width());
    }
    // OpenDocument puts a page border and its padding inside the margins: the model measures to the text.
    let [top, right, bottom, left] = border_room(&page);
    (page.margins.top, page.margins.bottom) = (page.margins.top + top, page.margins.bottom + bottom);
    (page.margins.left, page.margins.right) = (page.margins.left + left, page.margins.right + right);
    (page.header_distance, page.footer_distance) = (page.header_distance + top, page.footer_distance + bottom);
    page
}

/// Width and padding of each page border measured from the text: top, right, bottom, left.
pub(crate) fn border_room(page: &PageSetup) -> [Length; 4] {
    let borders = page.borders.filter(|b| b.from_text);
    let sides = borders.map_or([None; 4], |b| [b.top, b.right, b.bottom, b.left]);
    sides.map(|b| b.map_or(Length::ZERO, |b| b.width + b.padding))
}

/// Halfway between the two ends of a gradient.
fn mean_colour(gradient: &Element) -> Option<Color> {
    let end = |name: &str| gradient.attr(name).and_then(Color::from_hex);
    let (a, b) = (end("draw:start-color")?, end("draw:end-color")?);
    let mean = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
    Some(Color::rgb(mean(a.r, b.r), mean(a.g, b.g), mean(a.b, b.b)))
}

/// Space kept between the header or footer of a layout and the text, unless the text of it may use it.
fn header_gaps(layout: &Element) -> (i64, i64) {
    let gap = |name: &str, side: &str| {
        let style = layout.child(name).and_then(|s| s.child("style:header-footer-properties"));
        let fixed = style.filter(|s| s.attr("style:dynamic-spacing") != Some("true"));
        length(fixed, side).map_or(0, |v| v.0.max(0))
    };
    (gap("style:header-style", "fo:margin-bottom"), gap("style:footer-style", "fo:margin-top"))
}

const HEADERS: [&str; 6] =
    ["style:header", "style:header-first", "style:header-left", "style:footer", "style:footer-first", "style:footer-left"];

impl Reader<'_> {
    /// Width of the text on pages of a master.
    pub(super) fn text_room(&self, master: &str) -> Length {
        let layout = self.masters(master).0.and_then(|m| m.attr("style:page-layout-name"));
        let layout = layout.and_then(|n| self.pages.auto.get(&("page-layout".into(), n.into())));
        let page = setup(&layout.cloned().unwrap_or_default(), false, false);
        let gaps = page.columns.gap * i64::from(page.columns.count.max(1) - 1);
        let room = (page.text_width() - gaps) / i64::from(page.columns.count.max(1));
        if room > Length::ZERO { room } else { super::DEFAULT_WIDTH }
    }

    pub(super) fn first_master(&self, body: &Element) -> String {
        let named = body.elements().find(|e| matches!(e.name.as_str(), "text:p" | "text:h" | "table:table" | "text:list"));
        let master = named.and_then(|e| {
            let (family, attr) = if e.name == "table:table" { ("table", "table:style-name") } else { ("paragraph", "text:style-name") };
            let style = self.auto.get(&(family.into(), e.attr(attr)?.into()))?;
            super::styles::master(style, None).map(|m| m.0)
        });
        master.unwrap_or_else(|| "Standard".into())
    }

    /// True when the paragraph style asks for a section beginning in a new column.
    pub(super) fn starts_column(&self, style: Option<&str>) -> bool {
        let style = style.and_then(|n| self.auto.get(&("paragraph".into(), n.into())));
        style.is_some_and(|s| s.attr("rt:section-start") == Some("NewColumn"))
    }

    /// Begins a new section when the block about to be added asks for one.
    pub(super) fn apply_break(&mut self, sink: &mut Sink, master: Option<(String, Option<u32>)>, new_column: bool) {
        let Some(builder) = sink.sections.as_mut() else { return };
        if master.is_none() && !new_column {
            return;
        }
        if !sink.blocks.is_empty() {
            builder.cut(std::mem::take(&mut sink.blocks));
        }
        let draft = &mut builder.current;
        if new_column {
            draft.start = SectionStart::NewColumn
        }
        if let Some((name, number)) = master {
            let room = self.text_room(&name);
            let Some(draft) = sink.sections.as_mut().map(|b| &mut b.current) else { return };
            self.room = room;
            draft.start = SectionStart::NewPage;
            draft.master = name;
            draft.number_start = number;
        }
    }

    pub(super) fn section(&mut self, e: &Element, sink: &mut Sink) -> Result<()> {
        let style = e.attr("text:style-name").and_then(|n| self.auto.get(&("section".into(), n.into())));
        let properties = style.and_then(|s| s.child("style:section-properties"));
        let children: Vec<&Element> = e.elements().filter(|c| c.name != "text:section-source").collect();
        // LibreOffice gives every section a column element; one column only matters in those we wrote.
        let ours = e.attr("text:name").is_some_and(|n| n.starts_with("RoSection"));
        let several = |c: &&Element| ours || c.attr("fo:column-count").is_some_and(|n| n != "1" && n != "0");
        let Some(element) = properties.and_then(|p| p.child("style:columns")).filter(several) else {
            let mut shell = e.clone();
            shell.children.clear();
            return self.wrapped(shell, &children, sink);
        };
        let columns = columns(element, super::DEFAULT_WIDTH);
        let Some(builder) = sink.sections.as_mut() else {
            return children.into_iter().try_for_each(|c| self.block(c, sink));
        };
        if !sink.blocks.is_empty() {
            builder.cut(std::mem::take(&mut sink.blocks));
        }
        let count = i64::from(columns.count.max(1));
        let narrow = (self.room - columns.gap * (count - 1)) / count;
        builder.current.columns = Some(columns);
        // A section fills its columns evenly, even with nothing after it; layout looks for this.
        if properties.is_some_and(|p| p.attr("text:dont-balance-text-columns") != Some("true")) {
            self.doc.meta.custom.insert("rt:balance-columns".into(), "true".into());
        }
        let outer = self.room;
        if narrow > Length::ZERO {
            self.room = narrow;
        }
        for child in children {
            self.block(child, sink)?;
        }
        self.room = outer;
        if let Some(builder) = sink.sections.as_mut() {
            close(&mut sink.blocks);
            builder.cut(std::mem::take(&mut sink.blocks));
        }
        Ok(())
    }

    /// The master page giving the setup, and the one giving the first page when it differs.
    fn masters(&self, name: &str) -> (Option<&Element>, Option<&Element>) {
        let master = self.pages.masters.get(name).or_else(|| self.pages.masters.get("Standard"));
        let next = master.and_then(|m| m.attr("style:next-style-name")).filter(|n| *n != name);
        match next.and_then(|n| self.pages.masters.get(n)) {
            Some(next) => (Some(next), master),
            None => (master, None),
        }
    }

    pub(super) fn build_section(&mut self, draft: Draft, previous: &mut Shown) -> Result<Section> {
        let (master, first) = self.masters(&draft.master);
        let (master, first) = (master.cloned(), first.cloned());
        let layout_name = master.as_ref().and_then(|m| m.attr("style:page-layout-name")).unwrap_or_default();
        let layout = self.pages.auto.get(&("page-layout".into(), layout_name.into())).cloned().unwrap_or_default();
        let has = |names: &[&str]| {
            let shown = |m: &Element| names.iter().any(|n| m.child(n).is_some_and(|h| h.attr("style:display") != Some("false")));
            master.as_ref().is_some_and(shown) || first.as_ref().is_some_and(shown)
        };
        let mut page = setup(&layout, has(&HEADERS[..3]), has(&HEADERS[3..]));
        page.first_page_differs = first.is_some()
            || master
                .as_ref()
                .is_some_and(|m| m.attr("rt:first-page") == Some("true") || m.child(HEADERS[1]).is_some() || m.child(HEADERS[4]).is_some());
        page.number_start = draft.number_start;
        page.line_numbering = self.pages.line_numbering;
        if let Some(columns) = draft.columns {
            page.columns = columns
        }
        if previous.master.as_deref() != Some(draft.master.as_str()) {
            let (header, footer) = self.headers(&draft.master, master.as_ref(), first.as_ref())?;
            // A page without what the one before showed must say that it shows nothing.
            let used = [true, page.first_page_differs, self.doc.settings.even_odd_headers];
            page.header = silence(header, &mut previous.header, master.as_ref(), &HEADERS[..3], used);
            page.footer = silence(footer, &mut previous.footer, master.as_ref(), &HEADERS[3..], used);
            previous.master = Some(draft.master.clone());
        }
        let id = rt_core::NodeId::new();
        // What the model cannot hold, layout looks for: the gap between a tall header or footer and the text, and
        // the other margins of a first page with a layout of its own.
        let gaps = header_gaps(&layout);
        if gaps != (0, 0) {
            self.doc.meta.custom.insert(format!("rt:header-gap:{}", id.0), format!("{} {}", gaps.0, gaps.1));
        }
        if let Some(first) = &first {
            let name = first.attr("style:page-layout-name").unwrap_or_default();
            let own = self.pages.auto.get(&("page-layout".into(), name.into())).cloned().unwrap_or_default();
            let shown = |names: &[&str]| names.iter().any(|n| first.child(n).is_some_and(|h| h.attr("style:display") != Some("false")));
            let setup = setup(&own, shown(&HEADERS[..3]), shown(&HEADERS[3..]));
            let gaps = header_gaps(&own);
            let values = [setup.margins.top, setup.margins.bottom, setup.header_distance, setup.footer_distance].map(|v| v.0);
            let sides = [setup.margins.left, setup.margins.right].map(|v| v.0);
            let [top, bottom, header, footer] = values;
            let value = format!("{top} {bottom} {header} {footer} {} {} {} {}", gaps.0, gaps.1, sides[0], sides[1]);
            self.doc.meta.custom.insert(format!("rt:first-page:{}", id.0), value);
        }
        Ok(Section { id, start: parity(draft.start, &layout), page, blocks: draft.blocks })
    }

    fn headers(&mut self, name: &str, master: Option<&Element>, first: Option<&Element>) -> Result<(HeaderFooter, HeaderFooter)> {
        if let Some(done) = self.pages.parsed.get(name) {
            return Ok(done.clone());
        }
        let body_room = self.room;
        self.room = self.text_room(name);
        let outer = std::mem::replace(&mut self.auto, std::mem::take(&mut self.pages.auto));
        self.styles.paragraphs.clear();
        let mut read = |m: Option<&Element>, tag: &str| -> Result<Option<Vec<Arc<Block>>>> {
            let element = m.and_then(|m| m.child(tag));
            match element.filter(|e| e.attr("style:display") != Some("false") && e.attr("rt:inherited").is_none()) {
                Some(e) if e.attr("rt:silent").is_some() => Ok(Some(Vec::new())),
                Some(e) => self.story(e.elements()).map(Some),
                None => Ok(None),
            }
        };
        let first = first.map(|f| (Some(f), "style:header", "style:footer"));
        let (from, header_tag, footer_tag) = first.unwrap_or((master, "style:header-first", "style:footer-first"));
        let result = (|| {
            Ok::<_, Error>((
                HeaderFooter { default: read(master, HEADERS[0])?, first: read(from, header_tag)?, even: read(master, HEADERS[2])? },
                HeaderFooter { default: read(master, HEADERS[3])?, first: read(from, footer_tag)?, even: read(master, HEADERS[5])? },
            ))
        })();
        self.pages.auto = std::mem::replace(&mut self.auto, outer);
        self.room = body_room;
        self.styles.paragraphs.clear();
        let result = result?;
        if result.0.even.is_some() || result.1.even.is_some() {
            self.doc.settings.even_odd_headers = true
        }
        self.pages.parsed.insert(name.into(), result.clone());
        Ok(result)
    }
}

/// Replaces absent headers by empty ones where the section before shows something.
fn silence(mut own: HeaderFooter, shown: &mut HeaderFooter, master: Option<&Element>, tags: &[&str], used: [bool; 3]) -> HeaderFooter {
    let slots = [(&mut own.default, &mut shown.default), (&mut own.first, &mut shown.first), (&mut own.even, &mut shown.even)];
    // A variant the page does not use says nothing.
    for (((slot, shown), tag), used) in slots.into_iter().zip(tags).zip(used) {
        let inherited = master.and_then(|m| m.child(tag)).is_some_and(|h| h.attr("rt:inherited").is_some());
        if used && slot.is_none() && !inherited && shown.as_ref().is_some_and(|p| !p.is_empty()) {
            *slot = Some(Vec::new())
        }
        if slot.is_some() {
            shown.clone_from(slot)
        }
    }
    own
}

/// What the sections so far leave in force.
#[derive(Default)]
pub(super) struct Shown {
    master: Option<String>,
    header: HeaderFooter,
    footer: HeaderFooter,
}

/// Layouts kept for right or left pages make a section start on an odd or even page.
fn parity(start: SectionStart, layout: &Element) -> SectionStart {
    match (start, layout.attr("style:page-usage")) {
        (SectionStart::NewPage, Some("right")) => SectionStart::OddPage,
        (SectionStart::NewPage, Some("left")) => SectionStart::EvenPage,
        _ => start,
    }
}

/// `50%` of the text width, for tables sized relatively.
pub(super) fn relative(text: &str) -> Option<f64> {
    parse_percent(text).filter(|v| *v > 0.0)
}
