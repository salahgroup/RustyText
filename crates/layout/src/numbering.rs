//! What depends on the whole document: list numbers, note numbers, captions, headings and bookmarks.

use rt_core::NodeId;
use rt_document::{
    Block, CharFormat, Document, FieldKind, Inline, ListId, ListRef, MarkKind, Marker, NoteId, NoteKind, NumberFormat, Paragraph, Restart,
    StyleId,
};
use std::collections::HashMap;
use std::sync::Arc;

/// Tables nested deeper than this are not walked nor laid out.
pub(crate) const MAX_DEPTH: usize = 24;

#[derive(Default, PartialEq)]
pub(crate) struct Numbers {
    pub labels: HashMap<NodeId, (String, CharFormat, rt_core::Length)>,
    pub notes: HashMap<NoteId, String>,
    /// Value of each caption counter field, by paragraph and inline index.
    pub sequences: HashMap<(NodeId, usize), String>,
    /// Outline level and text of each heading, with the paragraphs that follow it up to the next one.
    pub headings: Vec<(u8, String)>,
    /// Number of headings seen before each paragraph that asks for a chapter.
    pub chapter_at: HashMap<NodeId, usize>,
    pub bookmarks: HashMap<String, String>,
}

impl Numbers {
    /// The heading of `level` in force for a paragraph.
    pub(crate) fn chapter(&self, paragraph: NodeId, level: u8) -> Option<&str> {
        let seen = *self.chapter_at.get(&paragraph)?;
        self.headings.get(..seen)?.iter().rev().find(|h| h.0 == level).map(|h| h.1.as_str())
    }
}

struct Walk<'a> {
    doc: &'a Document,
    out: Numbers,
    lists: HashMap<ListId, [Option<u32>; 9]>,
    footnotes: u32,
    endnotes: u32,
    sequences: HashMap<&'a str, u32>,
    /// List and outline level each paragraph style gives, so that its ancestors are walked once.
    styles: HashMap<&'a StyleId, (Option<ListRef>, u8)>,
}

pub(crate) fn number(doc: &Document) -> Numbers {
    let mut walk = Walk {
        doc,
        out: Numbers::default(),
        lists: HashMap::new(),
        footnotes: 0,
        endnotes: 0,
        sequences: HashMap::new(),
        styles: HashMap::new(),
    };
    for section in &doc.sections {
        if doc.settings.footnotes.restart == Restart::EachSection {
            walk.footnotes = 0;
        }
        if doc.settings.endnotes.restart == Restart::EachSection {
            walk.endnotes = 0;
        }
        walk.blocks(&section.blocks, 0);
    }
    walk.out
}

impl<'a> Walk<'a> {
    fn blocks(&mut self, blocks: &'a [Arc<Block>], depth: usize) {
        for block in blocks {
            match &**block {
                Block::Paragraph(p) => self.paragraph(p),
                Block::Table(t) if depth < MAX_DEPTH => {
                    t.rows.iter().flat_map(|r| &r.cells).for_each(|c| self.blocks(&c.blocks, depth + 1));
                }
                Block::Table(_) => {}
            }
        }
    }

    fn paragraph(&mut self, p: &'a Paragraph) {
        let (style_list, style_level) = self.style(&p.style);
        if let Some(list) = p.list.or(style_list).filter(|l| l.list.0 != 0) {
            self.label(p, list);
        }
        let level = p.props.outline_level.unwrap_or(style_level);
        if level > 0 {
            self.out.headings.push((level, p.plain_text()));
        }
        for (index, inline) in p.inlines.iter().enumerate() {
            match inline {
                Inline::Note(id) => self.note(*id),
                Inline::Field(f) => match &f.kind {
                    FieldKind::Sequence { name, format } => {
                        let n = self.sequences.entry(name.as_str()).or_insert(0);
                        *n = n.saturating_add(1);
                        let text = format.write(*n);
                        self.out.sequences.insert((p.id, index), text);
                    }
                    FieldKind::Chapter { .. } => {
                        self.out.chapter_at.insert(p.id, self.out.headings.len());
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        for mark in &p.marks {
            if let MarkKind::Bookmark { name } = &mark.kind {
                let text = p.text.get(mark.range.clone()).unwrap_or_default().replace(rt_document::OBJECT, "");
                self.out.bookmarks.entry(name.clone()).or_insert(text);
            }
        }
    }

    fn style(&mut self, id: &'a StyleId) -> (Option<ListRef>, u8) {
        let doc = self.doc;
        *self.styles.entry(id).or_insert_with(|| {
            let chain = doc.styles.chain(id);
            (chain.iter().find_map(|s| s.list), chain.iter().find_map(|s| s.para.outline_level).unwrap_or(0))
        })
    }

    fn note(&mut self, id: NoteId) {
        let Some(note) = self.doc.notes.get(&id) else { return };
        if let Some(custom) = &note.custom {
            self.out.notes.insert(id, custom.clone());
            return;
        }
        let (settings, count) = match note.kind {
            NoteKind::Footnote => (&self.doc.settings.footnotes, &mut self.footnotes),
            NoteKind::Endnote => (&self.doc.settings.endnotes, &mut self.endnotes),
        };
        let text = settings.format.write(settings.start.saturating_add(*count));
        *count = count.saturating_add(1);
        self.out.notes.insert(id, text);
    }

    fn label(&mut self, p: &Paragraph, list: ListRef) {
        let Some(def) = self.doc.lists.get(&list.list) else { return };
        let index = usize::from(list.level.min(8));
        let Some(level) = def.levels.get(index) else { return };
        let counters = self.lists.entry(list.list).or_insert([None; 9]);
        let start = |i: usize| def.levels.get(i).map_or(1, |l| l.start);
        let value = match (list.restart, counters.get(index).copied().flatten()) {
            (Some(restart), _) => restart,
            (None, Some(n)) => n.saturating_add(1),
            (None, None) => level.start,
        };
        if let Some(c) = counters.get_mut(index) {
            *c = Some(value);
        }
        // Deeper levels start again under this one.
        counters.iter_mut().skip(index + 1).for_each(|c| *c = None);
        let text = match &level.marker {
            Marker::None => return,
            Marker::Bullet(sign) => sign.clone(),
            Marker::Number { format, template } => {
                let written = |i: usize| {
                    let format = def.levels.get(i).map_or(*format, |l| match l.marker {
                        Marker::Number { format, .. } => format,
                        _ => NumberFormat::None,
                    });
                    format.write(counters.get(i).copied().flatten().unwrap_or_else(|| start(i)))
                };
                fill(template, written)
            }
        };
        let mut format = self.doc.mark_format(p);
        apply(&mut format, &level.char);
        self.out.labels.insert(p.id, (text, format, level.gap));
    }
}

/// Replaces `%1` to `%9` with the number of that level.
fn fill(template: &str, number: impl Fn(usize) -> String) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek().and_then(|d| d.to_digit(10)) {
            Some(d @ 1..=9) if c == '%' => {
                chars.next();
                out.push_str(&number(d as usize - 1));
            }
            _ => out.push(c),
        }
        if out.len() > 1024 {
            break;
        }
    }
    out
}

/// The marker keeps the look of the paragraph mark except for what the level sets.
fn apply(format: &mut CharFormat, over: &rt_document::CharProps) {
    if let Some(font) = &over.font {
        format.font.clone_from(font);
    }
    format.size = over.size.unwrap_or(format.size);
    format.bold = over.bold.unwrap_or(format.bold);
    format.italic = over.italic.unwrap_or(format.italic);
    format.color = over.color.unwrap_or(format.color);
    format.underline = over.underline.unwrap_or(format.underline);
}
