//! Block level content: paragraphs, tables and what wraps them.

use super::{Reader, alternate, field};
use crate::keep::marker;
use crate::xml::{self, Element};
use rt_core::Result;
use rt_document::{Block, Inline, Paragraph, Section};
use std::sync::Arc;

const MAX_BLOCKS: usize = 1_000_000;

fn empty_paragraph() -> Arc<Block> {
    Arc::new(Block::Paragraph(Paragraph::default()))
}

/// Every container needs a paragraph at its end for the caret.
pub(super) fn close_container(blocks: &mut Vec<Arc<Block>>) {
    if !matches!(blocks.last().map(|b| &**b), Some(Block::Paragraph(_))) {
        blocks.push(empty_paragraph());
    }
}

/// Markers around the blocks of a content control, on the first and last paragraph.
fn wrap(blocks: &mut [Arc<Block>], xml: String) -> bool {
    let ends_fit = |b: Option<&Arc<Block>>| b.is_some_and(|b| b.as_paragraph().is_some());
    if !ends_fit(blocks.first()) || !ends_fit(blocks.last()) {
        return false;
    }
    let unknown = |format: &str, xml: String| Inline::Unknown { format: format.into(), xml, fallback: String::new() };
    if let Some(Block::Paragraph(p)) = blocks.first_mut().map(Arc::make_mut) {
        let mut b = super::builder::Builder { p: std::mem::take(p), ..Default::default() };
        b.insert_inline(0, unknown(marker::BLOCK_SDT_START, xml));
        *p = b.finish();
    }
    if let Some(Block::Paragraph(p)) = blocks.last_mut().map(Arc::make_mut) {
        let mut b = super::builder::Builder { p: std::mem::take(p), ..Default::default() };
        b.inline(unknown(marker::BLOCK_SDT_END, String::new()), None, &Default::default());
        *p = b.finish();
    }
    true
}

/// `w:sdt` without its content.
pub(super) fn sdt_properties(e: &Element, namespaces: &[(String, String)]) -> String {
    let mut shell = Element::new("w:sdt");
    for child in e.elements().filter(|c| c.name != "w:sdtContent") {
        shell.push(child.clone());
    }
    xml::fragment(&shell, namespaces)
}

impl Reader<'_> {
    /// The blocks of a cell, header, note or text box: never empty.
    pub(super) fn container(&mut self, parent: &Element) -> Result<Vec<Arc<Block>>> {
        let mut blocks = Vec::new();
        let mut cap = None;
        for e in parent.elements() {
            self.block(e, &mut blocks, &mut cap)?;
        }
        self.flush_drop_cap(&mut blocks, cap);
        close_container(&mut blocks);
        // Section breaks only mean something in the body.
        self.section_end = None;
        Ok(blocks)
    }

    fn flush_drop_cap(&mut self, blocks: &mut Vec<Arc<Block>>, cap: Option<Paragraph>) {
        blocks.extend(cap.map(|p| Arc::new(Block::Paragraph(p))));
    }

    /// Splits the body at each paragraph that ends a section.
    pub(super) fn sections(&mut self, body: &Element) -> Result<Vec<Section>> {
        let (mut sections, mut blocks, mut cap) = (Vec::new(), Vec::new(), None);
        for e in body.elements() {
            if e.name == "w:sectPr" {
                continue;
            }
            self.block(e, &mut blocks, &mut cap)?;
            if let Some(properties) = self.section_end.take()
                && sections.len() < 10_000
            {
                close_container(&mut blocks);
                sections.push(self.section(Some(&properties), std::mem::take(&mut blocks))?);
            }
        }
        self.flush_drop_cap(&mut blocks, cap);
        close_container(&mut blocks);
        sections.push(self.section(body.child("w:sectPr"), blocks)?);
        Ok(sections)
    }

    fn splice(&mut self, parent: &Element, out: &mut Vec<Arc<Block>>, cap: &mut Option<Paragraph>) -> Result<()> {
        parent.elements().try_for_each(|c| self.block(c, out, cap))
    }

    fn block_sdt(&mut self, e: &Element, out: &mut Vec<Arc<Block>>, cap: &mut Option<Paragraph>) -> Result<()> {
        let Some(content) = e.child("w:sdtContent") else { return Ok(()) };
        let first = out.len();
        self.splice(content, out, cap)?;
        let xml = sdt_properties(e, &self.namespaces);
        if !wrap(out.get_mut(first..).unwrap_or_default(), xml) {
            self.losses.insert("content control around a table at its edge".into());
        }
        Ok(())
    }

    fn block(&mut self, e: &Element, out: &mut Vec<Arc<Block>>, cap: &mut Option<Paragraph>) -> Result<()> {
        if out.len() >= MAX_BLOCKS {
            return Err(rt_core::Error::TooLarge("too many paragraphs".into()));
        }
        match e.name.as_str() {
            "w:p" => self.paragraph_block(e, out, cap)?,
            "w:tbl" => {
                self.flush_drop_cap(out, cap.take());
                if let Some(table) = self.table(e)? {
                    out.push(Arc::new(Block::Table(table)));
                }
            }
            "w:sdt" => self.block_sdt(e, out, cap)?,
            "w:customXml" | "w:smartTag" => self.splice(e, out, cap)?,
            "w:ins" | "w:del" | "w:moveFrom" | "w:moveTo" => {
                self.push_revision(e);
                let result = self.splice(e, out, cap);
                self.story.revisions.pop();
                result?;
            }
            "mc:AlternateContent" => {
                if let Some(branch) = alternate(e) {
                    self.splice(branch, out, cap)?;
                }
            }
            "w:bookmarkStart" | "w:bookmarkEnd" | "w:commentRangeStart" | "w:commentRangeEnd" => self.range_between(e),
            "m:oMathPara" | "m:oMath" => {
                let mut p = Element::new("w:p");
                p.push(e.clone());
                self.story.plans.extend(field::plan(&p));
                self.paragraph_block(&p, out, cap)?;
            }
            "w:tcPr" | "w:sectPr" | "w:proofErr" | "w:permStart" | "w:permEnd" => {}
            other => {
                self.losses.insert(format!("element {other} between paragraphs"));
            }
        }
        Ok(())
    }
}
