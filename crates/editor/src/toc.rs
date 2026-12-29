//! Table of contents built from the headings.

use crate::Op;
use crate::access;
use crate::para::{self, Format};
use rt_document::{
    Block, Field, FieldKind, Inline, MarkKind, ParaProps, Paragraph, Position, Story, Style, StyleId, StyleKind, TabAlign, TabLeader,
    TabStop,
};
use std::collections::HashSet;
use std::sync::Arc;

fn toc_level(style: &StyleId) -> Option<u8> {
    style.0.strip_prefix("TOC")?.parse().ok().filter(|l| (1..=9).contains(l))
}

struct Heading {
    at: Position,
    level: u8,
    text: String,
    bookmark: Option<String>,
}

impl Op<'_> {
    fn headings(&self, levels: u8) -> Vec<Heading> {
        let mut out = Vec::new();
        access::walk_story(self.tx.doc, Story::Body, &mut |path, p| {
            let level = self.tx.doc.para_format(p).outline_level;
            let text = p.plain_text().replace(['\n', '\t'], " ").trim().to_owned();
            if level == 0 || level > levels || text.is_empty() || toc_level(&p.style).is_some() {
                return;
            }
            let bookmark = p.marks.iter().find_map(|m| match &m.kind {
                MarkKind::Bookmark { name } if name.starts_with("_Toc") => Some(name.clone()),
                _ => None,
            });
            out.push(Heading { at: Position { story: Story::Body, path: path.clone(), offset: 0 }, level, text, bookmark });
        });
        out
    }

    fn define_toc_styles(&mut self, levels: u8) {
        let mut styles = (*self.tx.doc.styles).clone();
        let width = self.tx.doc.sections.first().map_or_else(Default::default, |s| s.page.text_width());
        for level in 1..=levels {
            styles.styles.entry(StyleId(format!("TOC{level}"))).or_insert_with(|| Style {
                based_on: Some(StyleId::normal()),
                para: ParaProps {
                    indent_start: Some(rt_core::Length::cm(0.5) * i64::from(level - 1)),
                    space_after: Some(rt_core::Length::pt(4.0)),
                    tabs: Some(vec![TabStop { position: width, align: TabAlign::End, leader: TabLeader::Dots }]),
                    ..ParaProps::default()
                },
                built_in: true,
                ..Style::new(&format!("TOC {level}"), StyleKind::Paragraph)
            });
        }
        self.tx.styles(styles);
    }

    /// One paragraph per heading, bookmarking the headings that have no bookmark yet.
    fn toc_entries(&mut self, levels: u8) -> Vec<Arc<Block>> {
        let headings = self.headings(levels);
        if headings.is_empty() {
            return Vec::new();
        }
        self.define_toc_styles(levels);
        let mut used: HashSet<String> = headings.iter().filter_map(|h| h.bookmark.clone()).collect();
        let mut next = 0_usize;
        let mut entries = Vec::new();
        for h in headings {
            let name = h.bookmark.clone().unwrap_or_else(|| {
                let name = loop {
                    next += 1;
                    let name = format!("_Toc{next}");
                    if used.insert(name.clone()) {
                        break name;
                    }
                };
                if let Some(p) = self.tx.para_mut(&h.at) {
                    let all = 0..p.text.len();
                    para::add_mark(p, all, MarkKind::Bookmark { name: name.clone() });
                }
                name
            });
            let text: String = h.text.chars().filter(|&c| c != rt_document::OBJECT).collect();
            let mut p = Paragraph::styled(&format!("{text}\t"), StyleId(format!("TOC{}", h.level)));
            let field = Field { kind: FieldKind::Reference { bookmark: name.clone(), page: true }, result: String::new() };
            let end = p.text.len();
            para::insert_inline(&mut p, end, Inline::Field(field), &Format::default());
            let all = 0..p.text.len();
            para::add_mark(&mut p, all, MarkKind::Link { url: format!("#{name}"), title: String::new() });
            entries.push(Arc::new(Block::Paragraph(p)));
        }
        entries
    }

    pub(crate) fn insert_toc(&mut self, levels: u8) {
        if self.sel.head.story != Story::Body {
            return;
        }
        self.sel = rt_document::Range::caret(self.sel.ordered().0.clone());
        let entries = self.toc_entries(levels.clamp(1, 9));
        if entries.is_empty() {
            return;
        }
        if self.sel.head.offset > 0 {
            self.split_paragraph();
        }
        let head = self.sel.head.clone();
        let Some((rt_document::Step::Block(i), prefix)) = head.path.split_last() else { return };
        let count = entries.len();
        self.tx.splice(head.story, prefix, *i, 0, entries);
        self.caret_at(head.story, prefix, i + count, 0);
    }

    /// Rebuilds the first table of contents of the body.
    pub(crate) fn update_toc(&mut self) {
        let blocks: Vec<Option<u8>> =
            self.tx.doc.sections.iter().flat_map(|s| &s.blocks).map(|b| b.as_paragraph().and_then(|p| toc_level(&p.style))).collect();
        let Some(from) = blocks.iter().position(Option::is_some) else { return };
        // A table of contents does not cross a section break.
        let section = self.tx.doc.locate(from).map(|l| l.0);
        let count = blocks[from..]
            .iter()
            .enumerate()
            .take_while(|(i, level)| level.is_some() && self.tx.doc.locate(from + i).map(|l| l.0) == section)
            .count();
        let levels = blocks[from..from + count].iter().flatten().copied().max().unwrap_or(3);
        let entries = self.toc_entries(levels);
        if !entries.is_empty() {
            self.replace_blocks(Story::Body, &[], from, from + count - 1, entries);
        }
    }
}
