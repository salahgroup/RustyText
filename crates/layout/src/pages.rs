//! A new page: its size, number, header and footer, and the room left for the body.

use crate::fields::PageContext;
use crate::floats::{self, Frames};
use crate::limits;
use crate::measure::Measurer;
use crate::place::{self, Placed, Target};
use crate::units::{Unit, UnitKind, stack};
use rt_core::{Color, Length, Point, Rect, Size};
use rt_document::{Document, Drawing, HeaderVariant, NumberFormat, PageBorders, PageSetup, Step, Story};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct PageBuild {
    pub size: Size,
    pub background: Option<Color>,
    pub borders: Option<PageBorders>,
    pub number: u32,
    pub format: NumberFormat,
    pub section: usize,
    pub items: Vec<Placed>,
    /// Room between header and footer.
    pub body: Rect,
}

/// Smallest usable page and text area, whatever the file says.
const MIN_AREA: Length = Length(36 * Length::PER_POINT);
const MAX_PAGE: Length = Length(14_400 * Length::PER_POINT);

pub(crate) fn text_left(setup: &PageSetup) -> Length {
    setup.margins.left + setup.gutter
}

/// Columns of a section as (left, width).
pub(crate) fn columns(setup: &PageSetup) -> Vec<(Length, Length)> {
    let setup = &limits::page(setup);
    let width = setup.text_width().max(MIN_AREA);
    let left = text_left(setup);
    let spec = &setup.columns;
    let count = i64::from(spec.count.clamp(1, 45));
    if spec.widths.len() > 1 {
        let mut x = left;
        return spec
            .widths
            .iter()
            .take(45)
            .map(|&(w, gap)| {
                let column = (x, w.max(MIN_AREA));
                x += column.1 + gap;
                column
            })
            .collect();
    }
    let gap = spec.gap.max(Length::ZERO);
    let each = ((width - gap * (count - 1)) / count).max(MIN_AREA);
    (0..count).map(|i| (left + (each + gap) * i, each)).collect()
}

/// The header or footer in force: a section without its own repeats the previous one.
fn blocks_of<'a>(
    m: &Measurer<'a>,
    section: usize,
    footer: bool,
    variant: HeaderVariant,
) -> Option<(usize, &'a Vec<std::sync::Arc<rt_document::Block>>)> {
    let sections = m.env.doc.sections.get(..=section)?;
    sections.iter().enumerate().rev().find_map(|(i, s)| {
        let part = if footer { &s.page.footer } else { &s.page.header };
        Some((i, part.get(variant)?))
    })
}

pub(crate) fn new_page(m: &mut Measurer<'_>, section: usize, number: u32, first: bool, count: &PageContext<'_>) -> PageBuild {
    let doc = m.env.doc;
    let mut setup = doc.sections.get(section).map(|s| limits::page(&s.page)).unwrap_or_default();
    let size = page_size(&setup);
    let variant = if first && setup.first_page_differs {
        HeaderVariant::First
    } else if doc.settings.even_odd_headers && number % 2 == 0 {
        HeaderVariant::Even
    } else {
        HeaderVariant::Default
    };
    let mut page = PageBuild {
        size,
        background: setup.background,
        borders: setup.borders,
        number,
        format: setup.number_format,
        section,
        items: Vec::new(),
        body: Rect::default(),
    };
    let width = setup.text_width().max(MIN_AREA);
    let left = text_left(&setup);
    let height = size.height - setup.margins.top - setup.margins.bottom;
    let sheet = (size, Rect::new(left, setup.margins.top, width, height));
    let context = PageContext { number, format: Some(setup.number_format), sheet, ..*count };
    let id = doc.sections.get(section).map_or(0, |s| s.id.0);
    let numbers = |key: &str| -> Vec<Length> {
        let value = doc.meta.custom.get(&format!("rt:{key}:{id}")).map(String::as_str).unwrap_or_default();
        value.split(' ').map_while(|v| v.parse().ok()).map(|v| limits::size(Length(v))).collect()
    };
    let mut gaps = numbers("header-gap");
    if variant == HeaderVariant::First
        && let [top, bottom, header, footer, head_gap, foot_gap, ..] = numbers("first-page")[..]
    {
        (setup.margins.top, setup.margins.bottom) = (top, bottom);
        (setup.header_distance, setup.footer_distance) = (header, footer);
        gaps = vec![head_gap, foot_gap];
    }
    let mut top = setup.margins.top.max(Length::ZERO);
    let mut bottom = size.height - setup.margins.bottom.max(Length::ZERO);
    // Floating drawings of the header and footer, each with the column and paragraph it is placed against.
    let mut floating = Vec::new();
    for footer in [false, true] {
        let gap = gaps.get(usize::from(footer)).copied().unwrap_or_default();
        let Some((owner, blocks)) = blocks_of(m, section, footer, variant) else { continue };
        if blocks.is_empty() {
            continue;
        }
        let (units, height) = stack(blocks.iter().map(|b| m.block(b, width, &context, 0)));
        let y = if footer { size.height - setup.footer_distance - height } else { setup.header_distance };
        let story = if footer { Story::Footer { section: owner, variant } } else { Story::Header { section: owner, variant } };
        let area = Rect::new(left, y, width, height);
        // A tall header or footer pushes the body away.
        if footer {
            bottom = bottom.min(y - gap);
        } else {
            top = top.max(y + height + gap);
        }
        let target = Target { story, path: &[], area, page: context };
        let lead = units.first().map_or(Length::ZERO, |u| u.top);
        place::units(m, &mut page.items, &units, Point::new(left, y + lead), &target);
        floating.extend(anchored(&units, y));
    }
    // Headers taller than the page still leave a strip for the text.
    top = top.min(size.height - MIN_AREA);
    page.body = Rect::new(left, top, width, (bottom - top).max(MIN_AREA));
    for (drawing, paragraph) in floating {
        let frames = Frames { page: size, margin: page.body, column: (left, width), paragraph, even_page: number % 2 == 0 };
        let drawing = place::grown(m, drawing, &context);
        if let Some((area, _, behind)) = floats::locate(&drawing, &frames) {
            place::drawing_at(m, &mut page.items, &drawing, area, behind, &context, 0);
        }
    }
    page
}

/// The floating drawings anchored in a flow that starts at height `y`, with the top of their paragraph.
fn anchored(units: &[Unit], y: Length) -> impl Iterator<Item = (Arc<Drawing>, Length)> {
    units.iter().flat_map(move |unit| {
        let line = match &unit.kind {
            UnitKind::Line { para, line } => para.lines.get(*line),
            UnitKind::Row { .. } => None,
        };
        let top = line.map_or(Length::ZERO, |l| y + unit.top - l.top);
        line.into_iter().flat_map(move |l| l.anchored.iter().map(move |a| (a.1.clone(), top)))
    })
}

/// The page LibreOffice gives to endnotes: the size of the first section and margins of 2 cm.
pub(crate) fn endnote_page(doc: &Document, section: usize, number: u32) -> PageBuild {
    let first = doc.sections.first().map(|s| limits::page(&s.page)).unwrap_or_default();
    let size = page_size(&first);
    let margin = Length::cm(2.0);
    PageBuild {
        size,
        background: None,
        borders: None,
        number,
        format: first.number_format,
        section,
        items: Vec::new(),
        body: Rect::new(margin, margin, (size.width - margin * 2).max(MIN_AREA), (size.height - margin * 2).max(MIN_AREA)),
    }
}

fn page_size(setup: &PageSetup) -> Size {
    let clamp = |v: Length| v.max(MIN_AREA * 2).min(MAX_PAGE);
    Size::new(clamp(setup.size.width), clamp(setup.size.height))
}

impl PageBuild {
    pub(crate) fn clone_without_items(&self) -> Self {
        Self {
            size: self.size,
            background: self.background,
            borders: self.borders,
            number: self.number,
            format: self.format,
            section: self.section,
            items: Vec::new(),
            body: self.body,
        }
    }

    /// The same page after `shift` blocks were added before its text.
    pub(crate) fn shifted(&self, shift: isize) -> Self {
        let mut page = self.clone();
        for item in &mut page.items {
            if let Placed::Text(run) = item
                && run.story == Story::Body
                && let Some(Step::Block(block)) = run.path.first_mut()
            {
                *block = block.wrapping_add_signed(shift);
            }
        }
        page
    }
}
