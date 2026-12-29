//! Simple and complex fields, which may hold other fields and span several paragraphs.

use super::alternate;
use super::builder::Builder;
use crate::fields;
use crate::keep::marker;
use crate::values::on;
use crate::xml::Element;
use rt_document::{CharProps, Field, FieldKind, Inline, MarkKind, StyleId};
use std::collections::HashMap;
use std::ptr;

/// What is known of a complex field before reading it.
#[derive(Default, Clone)]
pub(super) struct Plan {
    instr: String,
    locked: bool,
    /// Begins and ends in the same paragraph.
    local: bool,
    /// Has a result or an end; a damaged field with neither would hide all the text after it.
    pub closed: bool,
}

pub(super) type Plans = HashMap<usize, Plan>;

struct Open {
    key: usize,
    instr: String,
    paragraph: usize,
    in_result: bool,
}

#[derive(Default)]
struct Scan {
    plans: Plans,
    open: Vec<Open>,
    paragraph: usize,
}

impl Scan {
    fn visit(&mut self, e: &Element) {
        match e.name.as_str() {
            "w:p" => self.paragraph += 1,
            "w:txbxContent" => {
                // A text box is its own flow of text.
                let outer = std::mem::take(&mut self.open);
                e.elements().for_each(|c| self.visit(c));
                self.open = outer;
                self.paragraph += 1;
                return;
            }
            "mc:AlternateContent" => {
                alternate(e).into_iter().flat_map(Element::elements).for_each(|c| self.visit(c));
                return;
            }
            "w:fldChar" => self.field_char(e),
            "w:instrText" | "w:delInstrText" => {
                if let Some(f) = self.open.last_mut().filter(|f| !f.in_result && f.instr.len() < 1 << 16) {
                    f.instr.push_str(&e.text());
                }
            }
            _ => {}
        }
        e.elements().for_each(|c| self.visit(c));
    }

    fn field_char(&mut self, e: &Element) {
        match e.attr("w:fldCharType") {
            Some("begin") if self.open.len() < 32 => {
                let key = ptr::from_ref(e) as usize;
                let locked = e.attr("w:fldLock").is_some_and(|v| on(Some(v)));
                self.plans.insert(key, Plan { locked, ..Plan::default() });
                self.open.push(Open { key, instr: String::new(), paragraph: self.paragraph, in_result: false });
            }
            Some("separate") => {
                if let Some(f) = self.open.last_mut() {
                    f.in_result = true;
                    if let Some(plan) = self.plans.get_mut(&f.key) {
                        plan.closed = true;
                    }
                }
            }
            Some("end") => {
                if let Some(f) = self.open.pop()
                    && let Some(plan) = self.plans.get_mut(&f.key)
                {
                    (plan.instr, plan.local) = (f.instr.trim().to_owned(), f.paragraph == self.paragraph);
                    plan.closed = true;
                }
            }
            _ => {}
        }
    }
}

/// Instructions of every field of a part, keyed by the element that begins it.
pub(super) fn plan(root: &Element) -> Plans {
    let mut scan = Scan::default();
    scan.visit(root);
    // Fields never closed: their instruction still matters.
    while let Some(f) = scan.open.pop() {
        if let Some(plan) = scan.plans.get_mut(&f.key) {
            plan.instr = f.instr;
        }
    }
    scan.plans
}

/// A complex field being read.
pub(super) struct Frame {
    plan: Plan,
    pub in_result: bool,
    start: usize,
    inlines: usize,
    paragraph: usize,
    format: (Option<StyleId>, CharProps),
}

fn unknown(format: &str, xml: String) -> Inline {
    Inline::Unknown { format: format.into(), xml, fallback: String::new() }
}

/// False for a `begin` that nothing ever closes: it is then ignored.
pub(super) fn is_closed(plans: &Plans, e: &Element) -> bool {
    plans.get(&(ptr::from_ref(e) as usize)).is_some_and(|p| p.closed)
}

/// Opens a field at the end of the paragraph.
pub(super) fn begin(b: &mut Builder, plans: &Plans, e: &Element, paragraph: usize, style: Option<&StyleId>, props: &CharProps) -> Frame {
    let plan = plans.get(&(ptr::from_ref(e) as usize)).cloned().unwrap_or_default();
    let frame =
        Frame { start: b.len(), inlines: b.p.inlines.len(), in_result: false, paragraph, format: (style.cloned(), props.clone()), plan };
    if !frame.plan.local {
        b.inline(unknown(marker::FIELD_START, frame.plan.instr.clone()), style, props);
    }
    frame
}

/// Closes a field: it becomes a model field, a link, or a pair of markers around its result.
pub(super) fn end(b: &mut Builder, frame: Frame, paragraph: usize) {
    if frame.plan.local && frame.paragraph == paragraph {
        finish(b, &frame.plan.instr, frame.plan.locked, frame.start, frame.inlines, frame.format);
    } else {
        let (style, props) = frame.format;
        b.inline(unknown(marker::FIELD_END, String::new()), style.as_ref(), &props);
    }
}

/// Turns what was read since `start` into the field or link `instr` describes.
pub(super) fn finish(b: &mut Builder, instr: &str, locked: bool, start: usize, inlines: usize, format: (Option<StyleId>, CharProps)) {
    if let Some((url, title)) = fields::hyperlink(instr) {
        b.mark(start..b.len(), MarkKind::Link { url, title });
        return;
    }
    let (style, props) = b.props_at(start).unwrap_or(format);
    let kind = fields::parse(instr, locked);
    // A field the model knows only holds text; an unknown one keeps a rich result as editable content.
    let plain = b.p.inlines.len() == inlines;
    let mut end = b.len();
    let mut uniform = true;
    for run in b.p.runs.iter().rev() {
        if end <= start || !uniform {
            break;
        }
        uniform = run.props == props && run.style == style;
        end -= run.len.min(end);
    }
    if plain && (uniform || !matches!(kind, FieldKind::Custom { .. })) {
        let result = b.p.text.get(start..).unwrap_or_default().to_owned();
        b.truncate(start, inlines);
        b.inline(Inline::Field(Field { kind, result }), style.as_ref(), &props);
    } else {
        b.insert_inline(start, unknown(marker::FIELD_START, instr.to_owned()));
        b.inline(unknown(marker::FIELD_END, String::new()), style.as_ref(), &props);
    }
}
