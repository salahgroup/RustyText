//! `w:r`: text, breaks, field characters, note references and drawings.

use super::builder::Builder;
use super::inline::{revision, text_of};
use super::{Reader, alternate, field};
use crate::keep::{self, marker};
use crate::values::{int, on};
use crate::xml::{self, Element};
use rt_core::{Length, Result};
use rt_document::{CharProps, Inline, MarkKind, NoteKind, RevisionKind, StyleId, VerticalPosition};

/// Shared by the pieces of one run.
struct RunContext {
    style: Option<StyleId>,
    props: CharProps,
    paragraph: usize,
    /// A note reference asked for the following text to be its sign.
    custom_note: Option<rt_document::NoteId>,
    sign: String,
}

impl Reader<'_> {
    /// `w:position` as a share of the effective font size.
    pub(super) fn raised(&self, up: Length, paragraph: &StyleId, style: Option<&StyleId>, props: &CharProps) -> VerticalPosition {
        let sheet = &self.styles.sheet;
        let in_chain = |id: &StyleId| sheet.chain(id).iter().find_map(|s| s.char.size);
        let size = props.size.or_else(|| style.and_then(in_chain)).or_else(|| in_chain(paragraph)).or(sheet.default_char.size);
        let size = size.unwrap_or(Length::pt(11.0));
        VerticalPosition::Custom { raise: up.0 as f64 / size.0.max(1) as f64, scale: 1.0 }
    }

    /// True while the text met belongs to a field instruction.
    fn in_instruction(&self) -> bool {
        self.story.fields.iter().any(|f| !f.in_result)
    }

    pub(super) fn run(&mut self, b: &mut Builder, e: &Element, paragraph: usize) -> Result<()> {
        let mut ctx = RunContext { style: None, props: CharProps::default(), paragraph, custom_note: None, sign: String::new() };
        let mut format_change = None;
        if let Some(rpr) = e.child("w:rPr") {
            (ctx.style, ctx.props) = self.run_properties(rpr, &b.p.style);
            if let Some(change) = rpr.child("w:rPrChange") {
                let (style, old) = change.child("w:rPr").map(|r| self.run_properties(r, &b.p.style)).unwrap_or_default();
                format_change = Some(revision(change, RevisionKind::Format(Box::new(old), style)));
            }
        }
        let start = b.len();
        for child in e.elements() {
            self.run_child(b, child, &mut ctx)?;
        }
        if let Some(change) = format_change.filter(|_| b.len() > start) {
            b.mark(start..b.len(), MarkKind::Revision(change));
        }
        if let Some(note) = ctx.custom_note {
            self.set_note_sign(note, ctx.sign);
        }
        Ok(())
    }

    fn field_char(&mut self, b: &mut Builder, e: &Element, ctx: &RunContext) {
        match e.attr("w:fldCharType") {
            Some("begin") if self.story.fields.len() < 32 && field::is_closed(&self.story.plans, e) => {
                let frame = field::begin(b, &self.story.plans, e, ctx.paragraph, ctx.style.as_ref(), &ctx.props);
                self.story.fields.push(frame);
            }
            Some("separate") => {
                if let Some(frame) = self.story.fields.last_mut() {
                    frame.in_result = true;
                }
            }
            Some("end") => {
                if let Some(frame) = self.story.fields.pop() {
                    field::end(b, frame, ctx.paragraph);
                }
            }
            _ => {}
        }
    }

    fn keep_in_run(&mut self, b: &mut Builder, e: &Element, ctx: &RunContext) -> Result<()> {
        let mut copy = e.clone();
        keep::detach(&mut copy, self.package, &self.rels, &mut self.parts)?;
        let fallback = match e.name.as_str() {
            // The character of a symbol font, at its code point.
            "w:sym" => e.attr("w:char").and_then(|c| u32::from_str_radix(c, 16).ok()).and_then(char::from_u32).map(String::from),
            _ => Some(text_of(e)),
        };
        let xml = xml::fragment(&copy, &self.namespaces);
        let inline = Inline::Unknown { format: marker::RUN.into(), xml, fallback: fallback.unwrap_or_default() };
        b.inline(inline, ctx.style.as_ref(), &ctx.props);
        Ok(())
    }

    fn note_reference(&mut self, b: &mut Builder, e: &Element, kind: NoteKind, ctx: &mut RunContext) {
        let Some(id) = e.attr("w:id").and_then(int).and_then(|i| self.notes.get(&(kind == NoteKind::Endnote, i))).copied() else { return };
        b.inline(Inline::Note(id), ctx.style.as_ref(), &ctx.props);
        if e.attr("w:customMarkFollows").is_some_and(|v| on(Some(v))) {
            ctx.custom_note = Some(id);
        }
    }

    /// A comment without a range points at one place.
    fn comment_reference(&mut self, b: &mut Builder, e: &Element) {
        let Some(id) = e.attr("w:id").and_then(int).and_then(|i| self.comments.get(&i)).copied() else { return };
        if !self.ranged.contains(&id) {
            b.mark(b.len()..b.len(), MarkKind::Comment(id));
        }
    }

    fn picture(&mut self, b: &mut Builder, e: &Element, ctx: &RunContext) -> Result<()> {
        let drawing = match e.name.as_str() {
            "w:drawing" => self.drawing(e)?,
            _ => self.vml(e)?,
        };
        match drawing {
            Some(d) => b.inline(Inline::Drawing(Box::new(d)), ctx.style.as_ref(), &ctx.props),
            None => self.keep_in_run(b, e, ctx)?,
        }
        Ok(())
    }

    fn run_child(&mut self, b: &mut Builder, e: &Element, ctx: &mut RunContext) -> Result<()> {
        match e.name.as_str() {
            "w:rPr" | "w:lastRenderedPageBreak" => return Ok(()),
            "w:fldChar" => {
                self.field_char(b, e, ctx);
                return Ok(());
            }
            "w:instrText" | "w:delInstrText" => return Ok(()),
            _ if self.in_instruction() => return Ok(()),
            _ => {}
        }
        let (style, props) = (ctx.style.clone(), ctx.props.clone());
        let mut text = |t: &str| b.text(t, style.as_ref(), &props);
        match e.name.as_str() {
            "w:t" | "w:delText" if ctx.custom_note.is_some() => ctx.sign.push_str(&e.text()),
            "w:t" | "w:delText" => text(&e.text()),
            "w:tab" | "w:ptab" => text("\t"),
            "w:cr" => text("\u{2028}"),
            "w:noBreakHyphen" => text("\u{2011}"),
            "w:softHyphen" => text("\u{00AD}"),
            "w:br" => match e.attr("w:type") {
                Some("page") => b.inline(Inline::PageBreak, style.as_ref(), &props),
                Some("column") => b.inline(Inline::ColumnBreak, style.as_ref(), &props),
                _ => text("\u{2028}"),
            },
            "w:drawing" | "w:pict" => self.picture(b, e, ctx)?,
            "mc:AlternateContent" => match alternate(e) {
                Some(branch) => branch.elements().try_for_each(|c| self.run_child(b, c, ctx))?,
                None => self.keep_in_run(b, e, ctx)?,
            },
            "w:footnoteReference" => self.note_reference(b, e, NoteKind::Footnote, ctx),
            "w:endnoteReference" => self.note_reference(b, e, NoteKind::Endnote, ctx),
            "w:commentReference" => self.comment_reference(b, e),
            "w:footnoteRef" | "w:endnoteRef" | "w:annotationRef" | "w:separator" | "w:continuationSeparator" => {}
            _ => self.keep_in_run(b, e, ctx)?,
        }
        Ok(())
    }
}
