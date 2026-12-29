//! The body cut into sections, and the master pages with their layouts, headers and footers.

use super::paragraph::{MAX_STORIES, Place};
use super::prepare::Spans;
use super::{Writer, lists};
use crate::common::borders;
use crate::common::units::{color, length};
use crate::common::xml::{Element, parse_fragment};
use rt_core::Length;
use rt_document::{Block, Columns, HeaderFooter, Inline, ListId, PageSetup, Section, SectionStart};
use std::sync::Arc;

/// Says in the document that its columns are evened out; written on the sections, not as a property.
pub(super) const BALANCE_COLUMNS: &str = "rt:balance-columns";

fn master_name(section: usize) -> String {
    if section == 0 { "Standard".into() } else { format!("MP{section}") }
}

/// The master of a first page that has margins of its own; it leads to the master of the section.
fn first_master_name(section: usize) -> String {
    format!("{}_First", master_name(section))
}

fn new_page(start: SectionStart) -> bool {
    matches!(start, SectionStart::NewPage | SectionStart::EvenPage | SectionStart::OddPage)
}

/// An index or a named section around some of the blocks.
struct Wrapper {
    from: usize,
    to: usize,
    shell: Element,
    styles: Vec<Element>,
}

fn wrappers(blocks: &[Arc<Block>]) -> Vec<Wrapper> {
    let mut out = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        let Some(p) = block.as_paragraph() else { continue };
        for inline in &p.inlines {
            let Inline::Unknown { format, xml, .. } = inline else { continue };
            if format != "odf-wrapper" {
                continue;
            }
            let Ok(fragment) = parse_fragment(xml) else { continue };
            let Some(wrapper) = fragment.child("rt:wrapper") else { continue };
            let number = |e: &Element, name: &str| e.attr(name).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            let styles = wrapper.child("rt:styles").map_or_else(Vec::new, |s| s.elements().cloned().collect());
            let Some(shell) = wrapper.elements().find(|s| s.name.starts_with("text:")) else { continue };
            let from = i.saturating_sub(number(wrapper, "rt:before"));
            let to = from.saturating_add(number(shell, "rt:count")).clamp(i + 1, blocks.len().max(i + 1));
            let mut shell = shell.clone();
            shell.attrs.retain(|(k, _)| k != "rt:count");
            out.push(Wrapper { from, to, shell, styles });
        }
    }
    out
}

/// Blocks written into `parent`, grouping those of one list.
struct Flow {
    list: Option<(ListId, Vec<lists::Item>)>,
}

impl Flow {
    fn close(&mut self, parent: &mut Element) {
        if let Some((id, items)) = self.list.take() {
            parent.push(lists::tree(id, items))
        }
    }
}

impl Writer<'_> {
    /// Writes a flow of its own: a header, a note, a frame.
    pub(super) fn story(&mut self, blocks: &[Arc<Block>], parent: &mut Element) {
        if self.depth >= MAX_STORIES {
            return parent.push(Element::new("text:p"));
        }
        self.depth += 1;
        self.blocks(blocks, parent);
        self.depth -= 1;
    }

    pub(super) fn blocks(&mut self, blocks: &[Arc<Block>], parent: &mut Element) {
        let blocks = self.prepare(blocks);
        let spans = self.spans(&blocks);
        self.wrapped(&blocks, &spans, Place::default(), parent);
    }

    /// Blocks of a table cell: ranges are already known for the whole story.
    pub(super) fn cell_blocks(&mut self, blocks: &[Arc<Block>], spans: &Spans, parent: &mut Element) {
        let wrappers = wrappers(blocks);
        self.range(blocks, 0, blocks.len(), &wrappers, spans, &mut Place::default(), parent);
    }

    fn wrapped(&mut self, blocks: &[Arc<Block>], spans: &Spans, mut place: Place, parent: &mut Element) {
        let wrappers = wrappers(blocks);
        self.range(blocks, 0, blocks.len(), &wrappers, spans, &mut place, parent);
    }

    #[allow(clippy::too_many_arguments)]
    fn range(
        &mut self,
        blocks: &[Arc<Block>],
        from: usize,
        to: usize,
        wrappers: &[Wrapper],
        spans: &Spans,
        place: &mut Place,
        parent: &mut Element,
    ) {
        let mut flow = Flow { list: None };
        let mut i = from;
        while i < to {
            // The widest wrapper beginning here; the others are inside it.
            let found = wrappers.iter().enumerate().find(|(_, w)| w.from == i && w.to <= to);
            if let Some((n, wrapper)) = found {
                flow.close(parent);
                wrapper.styles.iter().for_each(|s| self.auto.keep(s.clone()));
                let mut shell = wrapper.shell.clone();
                let rest = wrappers.get(n + 1..).unwrap_or_default();
                if shell.name == "text:section" || shell.name == "text:index-title" {
                    self.range(blocks, i, wrapper.to, rest, spans, place, &mut shell);
                } else {
                    let mut body = Element::new("text:index-body");
                    self.range(blocks, i, wrapper.to, rest, spans, place, &mut body);
                    shell.push(body);
                }
                parent.push(shell);
                i = wrapper.to;
                continue;
            }
            let Some(block) = blocks.get(i) else { break };
            i += 1;
            let here = std::mem::take(place);
            match &**block {
                Block::Paragraph(p) => {
                    let last = flow.list.as_ref().and_then(|(id, items)| Some((*id, items.last()?.level)));
                    if here.master.is_none()
                        && here.section_start.is_none()
                        && let Some((id, level)) = last
                        && let Some(alone) = self.continuation(p, id, level)
                    {
                        // Ranges are known by the address of the original paragraph.
                        let element = self.paragraph_as(&alone, p, spans, &here);
                        if let Some(item) = flow.list.as_mut().and_then(|l| l.1.last_mut()) {
                            item.more.push(element)
                        }
                        continue;
                    }
                    let element = self.paragraph(p, spans, &here);
                    match self.item(p, element) {
                        Ok(item) => {
                            let id = p.list.map(|l| l.list).unwrap_or(ListId(0));
                            if flow.list.as_ref().is_some_and(|l| l.0 != id) {
                                flow.close(parent)
                            }
                            flow.list.get_or_insert_with(|| (id, Vec::new())).1.push(item);
                        }
                        Err(element) => {
                            flow.close(parent);
                            parent.push(element)
                        }
                    }
                }
                Block::Table(t) => {
                    flow.close(parent);
                    let table = self.table(t, spans, &here);
                    parent.push(table)
                }
            }
        }
        flow.close(parent);
    }

    /// The `office:text` element.
    pub(super) fn body(&mut self) -> Element {
        let mut body = Element::new("office:text");
        let sections = &self.doc.sections;
        // Spans are computed over the whole body so that ranges may cross sections.
        let prepared: Vec<Vec<Arc<Block>>> = sections.iter().map(|s| self.prepare(&s.blocks)).collect();
        let all: Vec<Arc<Block>> = prepared.iter().flatten().cloned().collect();
        let spans = self.spans(&all);
        let mut base = Columns::default();
        let mut wrapped_before = false;
        for (i, (section, blocks)) in sections.iter().zip(&prepared).enumerate() {
            let mut place = Place::default();
            let mut columns = None;
            if i == 0 || new_page(section.start) {
                base = section.page.columns.clone();
                let number = section.page.number_start;
                if self.first_page(section).is_some() {
                    place.master = Some((first_master_name(i), number));
                } else if i > 0 || number.is_some() {
                    place.master = Some((master_name(i), number));
                }
                wrapped_before = false;
            } else {
                place.section_start = Some(section.start);
                let same = section.page.columns == base;
                if !(same && (wrapped_before || section.start == SectionStart::NewColumn)) {
                    columns = Some(self.section_style(&section.page.columns));
                }
                wrapped_before = columns.is_some();
            }
            match columns {
                Some(style) => {
                    let mut e = Element::new("text:section").with("text:style-name", style).with("text:name", format!("RoSection{i}"));
                    self.wrapped(blocks, &spans, place, &mut e);
                    body.push(e)
                }
                None => self.wrapped(blocks, &spans, place, &mut body),
            }
        }
        body
    }

    fn section_style(&mut self, columns: &Columns) -> String {
        let balanced = self.doc.meta.custom.contains_key(BALANCE_COLUMNS);
        let mut properties = Element::new("style:section-properties").with("text:dont-balance-text-columns", (!balanced).to_string());
        properties.push(column_element(columns));
        let mut style = Element::new("style:style").with("style:family", "section");
        style.push(properties);
        self.auto.intern("Sect", style)
    }

    /// What must come before the text: tracked changes and the counters.
    pub(super) fn declarations(&mut self, body: &mut Element) {
        let mut first = Vec::new();
        if !self.changes.is_empty() {
            let track = self.doc.settings.track_changes.to_string();
            let mut changes = Element::new("text:tracked-changes").with("text:track-changes", track);
            std::mem::take(&mut self.changes).into_iter().for_each(|c| changes.push(c));
            first.push(changes)
        }
        if !self.user_fields.is_empty() {
            let mut declarations = Element::new("text:user-field-decls");
            std::mem::take(&mut self.user_fields).into_values().for_each(|e| declarations.push(e));
            first.push(declarations)
        }
        if !self.variables.is_empty() {
            let mut declarations = Element::new("text:variable-decls");
            std::mem::take(&mut self.variables).into_values().for_each(|e| declarations.push(e));
            first.push(declarations)
        }
        if !self.sequences.is_empty() {
            let mut declarations = Element::new("text:sequence-decls");
            for name in &self.sequences {
                let e = Element::new("text:sequence-decl").with("text:display-outline-level", "0");
                declarations.push(e.with("text:name", name.clone()))
            }
            first.push(declarations)
        }
        body.children.splice(0..0, first.into_iter().map(crate::common::xml::Node::Element));
    }

    /// The `office:master-styles` element; page layouts go to the automatic styles.
    pub(super) fn master_pages(&mut self) -> Element {
        let mut masters = Element::new("office:master-styles");
        let settings = &self.doc.settings;
        let even = self.doc.sections.iter().any(|s| s.page.header.even.is_some() || s.page.footer.even.is_some());
        if settings.even_odd_headers && !even {
            masters.set("rt:even-odd", "true")
        }
        // What the sections so far leave in force.
        let (mut header, mut footer) = (HeaderFooter::default(), HeaderFooter::default());
        for (i, section) in self.doc.sections.iter().enumerate() {
            keep(&mut header, &section.page.header);
            keep(&mut footer, &section.page.footer);
            if i == 0 || new_page(section.start) {
                match self.first_page(section) {
                    Some(values) => {
                        let (first, rest, gaps) = split(section, (&header, &footer), values);
                        let mut master = self.master_page(i, &first, (&first.page.header, &first.page.footer), Some(gaps));
                        master.set("style:name", first_master_name(i));
                        master.set("style:next-style-name", master_name(i));
                        masters.push(master);
                        masters.push(self.master_page(i, &rest, (&header, &footer), None))
                    }
                    None => masters.push(self.master_page(i, section, (&header, &footer), None)),
                }
            }
        }
        masters
    }

    /// Margins, distances and gaps of a first page laid out differently, as the reader noted them.
    fn first_page(&self, section: &Section) -> Option<[Length; 8]> {
        let value = self.doc.meta.custom.get(&format!("rt:first-page:{}", section.id.0))?;
        let values: Vec<Length> = value.split(' ').map_while(|v| v.parse().ok().map(Length)).collect();
        values.try_into().ok().filter(|_| section.page.first_page_differs)
    }

    fn master_page(
        &mut self,
        i: usize,
        section: &Section,
        shown: (&HeaderFooter, &HeaderFooter),
        gaps: Option<(Length, Length)>,
    ) -> Element {
        let page = &section.page;
        let visible = |h: &HeaderFooter| {
            let any = |v: &Option<Vec<Arc<Block>>>| v.as_ref().is_some_and(|b| !b.is_empty());
            any(&h.default) || (page.first_page_differs && any(&h.first)) || (self.doc.settings.even_odd_headers && any(&h.even))
        };
        let layout = self.page_layout(section, visible(shown.0), visible(shown.1), gaps);
        let mut e = Element::new("style:master-page").with("style:name", master_name(i)).with("style:page-layout-name", layout);
        if page.first_page_differs {
            e.set("rt:first-page", "true")
        }
        for (tags, own, shown) in [
            (["style:header", "style:header-left", "style:header-first"], &page.header, shown.0),
            (["style:footer", "style:footer-left", "style:footer-first"], &page.footer, shown.1),
        ] {
            if !visible(shown) {
                continue;
            }
            let variants = [
                (true, &own.default, &shown.default),
                (self.doc.settings.even_odd_headers, &own.even, &shown.even),
                (page.first_page_differs, &own.first, &shown.first),
            ];
            for (tag, (used, own, shown)) in tags.into_iter().zip(variants) {
                if !used {
                    continue;
                }
                let mut element = Element::new(tag);
                match (own, shown) {
                    (Some(blocks), _) if !blocks.is_empty() => self.story(blocks, &mut element),
                    // Shown by repeating an earlier one, which the reader must not take for its own.
                    (None, Some(blocks)) if !blocks.is_empty() => {
                        element.set("rt:inherited", "true");
                        self.story(blocks, &mut element)
                    }
                    (own, _) => {
                        element.set(if own.is_some() { "rt:silent" } else { "rt:inherited" }, "true");
                        element.push(Element::new("text:p"))
                    }
                }
                e.push(element)
            }
        }
        e
    }

    fn page_layout(&mut self, section: &Section, header: bool, footer: bool, gaps: Option<(Length, Length)>) -> String {
        // The margins of the file stop outside the page border.
        let mut page = section.page.clone();
        let [top, right, bottom, left] = crate::text::read::page::border_room(&page);
        let less = |value: Length, room: Length| (value - room).max(Length::ZERO);
        page.margins.top = less(page.margins.top, top);
        page.margins.bottom = less(page.margins.bottom, bottom);
        page.margins.left = less(page.margins.left, left);
        page.margins.right = less(page.margins.right, right);
        (page.header_distance, page.footer_distance) = (less(page.header_distance, top), less(page.footer_distance, bottom));
        let page = &page;
        let default = PageSetup::default();
        let mut p = Element::new("style:page-layout-properties")
            .with("fo:page-width", length(page.size.width))
            .with("fo:page-height", length(page.size.height))
            .with("style:print-orientation", if page.size.width > page.size.height { "landscape" } else { "portrait" })
            .with("fo:margin-left", length(page.margins.left))
            .with("fo:margin-right", length(page.margins.right))
            .with("style:num-format", lists::num_format(page.number_format));
        let mut edges = Vec::new();
        for (side, present, margin, distance, usual) in [
            ("top", header, page.margins.top, page.header_distance, default.header_distance),
            ("bottom", footer, page.margins.bottom, page.footer_distance, default.footer_distance),
        ] {
            let name = if side == "top" { "header" } else { "footer" };
            let outer = if present { margin.min(distance) } else { margin };
            p.set(&format!("fo:margin-{side}"), length(outer));
            if (present && outer != distance) || (!present && distance != usual) {
                p.set(&format!("rt:{name}-distance"), distance.0.to_string())
            }
            if present && margin < distance {
                p.set(&format!("rt:margin-{side}"), margin.0.to_string())
            }
            let mut style = Element::new(&format!("style:{name}-style"));
            if present {
                let room = (margin - distance).max(Length::ZERO);
                // The model has no gap to the text: leave what a line of text does not fill, so that a footer
                // stays near the bottom of its room.
                let read = self.doc.meta.custom.get(&format!("rt:header-gap:{}", section.id.0)).and_then(|v| v.split_once(' '));
                let read = read.map(|(head, foot)| if name == "header" { head } else { foot }).and_then(|v| v.parse().ok());
                let read = gaps.map(|(head, foot)| if name == "header" { head } else { foot }).or(read.map(Length));
                let gap = read.unwrap_or((room - Length::cm(0.5)).max(Length::ZERO));
                let side = if name == "header" { "fo:margin-bottom" } else { "fo:margin-top" };
                let properties = Element::new("style:header-footer-properties").with("fo:min-height", length(room));
                style.push(properties.with(side, length(gap)));
            }
            edges.push(style);
        }
        if page.gutter != Length::ZERO {
            p.set("loext:margin-gutter", length(page.gutter))
        }
        if let Some(c) = page.background {
            p.set("fo:background-color", color(c))
        }
        if let Some(b) = page.borders {
            for (side, border) in borders::SIDES.into_iter().zip([b.top, b.right, b.bottom, b.left]) {
                borders::write(&mut p, side, border)
            }
            p.set("rt:from-text", b.from_text.to_string())
        }
        if page.columns != Columns::default() {
            p.push(column_element(&page.columns))
        }
        let usage = match section.start {
            SectionStart::OddPage => Some("right"),
            SectionStart::EvenPage => Some("left"),
            _ => None,
        };
        p.push(footnote_separator());
        let mut layout = Element::new("style:page-layout").opt("style:page-usage", usage);
        layout.push(p);
        edges.into_iter().for_each(|e| layout.push(e));
        self.auto.intern("PL", layout)
    }
}

/// The section as its first page shows it, and as its other pages do.
fn split(section: &Section, shown: (&HeaderFooter, &HeaderFooter), values: [Length; 8]) -> (Section, Section, (Length, Length)) {
    let [top, bottom, header, footer, head_gap, foot_gap, left, right] = values;
    let mut first = section.clone();
    let only = |own: &HeaderFooter, shown: &HeaderFooter| HeaderFooter {
        default: own.first.clone().or_else(|| shown.first.clone()),
        ..HeaderFooter::default()
    };
    first.page.header = only(&section.page.header, shown.0);
    first.page.footer = only(&section.page.footer, shown.1);
    (first.page.margins.top, first.page.margins.bottom) = (top, bottom);
    (first.page.margins.left, first.page.margins.right) = (left, right);
    (first.page.header_distance, first.page.footer_distance) = (header, footer);
    first.page.first_page_differs = false;
    let mut rest = section.clone();
    rest.page.first_page_differs = false;
    (first, rest, (head_gap, foot_gap))
}

/// The variants a section sets replace those in force.
fn keep(shown: &mut HeaderFooter, own: &HeaderFooter) {
    for (shown, own) in [(&mut shown.default, &own.default), (&mut shown.first, &own.first), (&mut shown.even, &own.even)] {
        if own.is_some() {
            shown.clone_from(own)
        }
    }
}

/// The short line LibreOffice draws above footnotes.
fn footnote_separator() -> Element {
    Element::new("style:footnote-sep")
        .with("style:width", "0.018cm")
        .with("style:distance-before-sep", "0.101cm")
        .with("style:distance-after-sep", "0.101cm")
        .with("style:line-style", "solid")
        .with("style:adjustment", "left")
        .with("style:rel-width", "25%")
        .with("style:color", "#000000")
}

fn column_element(columns: &Columns) -> Element {
    let mut e = Element::new("style:columns").with("fo:column-count", columns.count.to_string());
    if columns.widths.is_empty() {
        e.set("fo:column-gap", length(columns.gap))
    }
    if let Some(line) = columns.separator {
        e.push(
            Element::new("style:column-sep")
                .with("style:width", length(line.width))
                .with("style:color", color(line.color.unwrap_or(rt_core::Color::BLACK)))
                .with("style:height", "100%"),
        )
    }
    let mut before = Length::ZERO;
    for (i, (width, gap)) in columns.widths.iter().enumerate() {
        let after = if i + 1 == columns.widths.len() { Length::ZERO } else { *gap / 2 };
        let total = *width + before + after;
        e.push(
            Element::new("style:column")
                .with("style:rel-width", format!("{}*", total.to_twips().max(1)))
                .with("fo:start-indent", length(before))
                .with("fo:end-indent", length(after))
                .with("rt:width", width.0.to_string())
                .with("rt:gap", gap.0.to_string()),
        );
        before = *gap - after;
    }
    e
}
