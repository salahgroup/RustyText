//! Runs, links, fields, pictures, notes and comments.

use super::{Place, Writer, escape, twips};
use crate::html::safe_url;
use crate::walk::{self, Piece, Segment};
use rt_document::CommentId;
use rt_document::{
    CharFormat, CharProps, Drawing, DrawingKind, Field, FieldKind, Inline, MarkKind, NoteId, NoteKind, Paragraph, RevisionKind,
    UnderlineStyle, VerticalPosition,
};
use std::fmt::Write;
use std::iter::Peekable;
use std::sync::Arc;

fn underline_word(style: UnderlineStyle) -> Option<&'static str> {
    Some(match style {
        UnderlineStyle::None => return None,
        UnderlineStyle::Single => "\\ul",
        UnderlineStyle::Double => "\\uldb",
        UnderlineStyle::Thick => "\\ulth",
        UnderlineStyle::Dotted => "\\uld",
        UnderlineStyle::Dashed => "\\uldash",
        UnderlineStyle::LongDash => "\\ulldash",
        UnderlineStyle::DotDash => "\\uldashd",
        UnderlineStyle::DotDotDash => "\\uldashdd",
        UnderlineStyle::Wave => "\\ulwave",
    })
}

/// Something written between two runs.
enum Event<'a> {
    Bookmark(&'static str, &'a str),
    CommentStart(CommentId),
    Comment(CommentId, bool),
}

/// Bookmarks and comments of a paragraph, in order of their place.
fn events(p: &Paragraph) -> Vec<(usize, Event<'_>)> {
    let mut out = Vec::new();
    for mark in &p.marks {
        let range = &mark.range;
        match &mark.kind {
            MarkKind::Bookmark { name } => {
                out.push((range.start, Event::Bookmark("bkmkstart", name)));
                out.push((range.end, Event::Bookmark("bkmkend", name)));
            }
            MarkKind::Comment(id) => {
                let ranged = range.start < range.end;
                if ranged {
                    out.push((range.start, Event::CommentStart(*id)));
                }
                out.push((range.end, Event::Comment(*id, ranged)));
            }
            _ => {}
        }
    }
    out.sort_by_key(|e| e.0);
    out
}

/// A field instruction for what RTF can compute.
fn instruction(field: &Field) -> Option<String> {
    Some(match &field.kind {
        FieldKind::PageNumber { .. } => "PAGE".into(),
        FieldKind::PageCount => "NUMPAGES".into(),
        FieldKind::Date { format, .. } => format!("DATE \\@ \"{format}\""),
        FieldKind::Time { format, .. } => format!("TIME \\@ \"{format}\""),
        FieldKind::Author => "AUTHOR".into(),
        FieldKind::Title => "TITLE".into(),
        FieldKind::Subject => "SUBJECT".into(),
        FieldKind::FileName { with_path } => if *with_path { "FILENAME \\p" } else { "FILENAME" }.into(),
        FieldKind::Reference { bookmark, page } => format!("{} {bookmark}", if *page { "PAGEREF" } else { "REF" }),
        _ => return None,
    })
}

impl<'a> Writer<'a> {
    /// The words for a resolved character format, after `\plain`.
    pub(super) fn char_format(&mut self, f: &CharFormat) {
        let font = self.font(&f.font);
        let _ = write!(self.out, "\\f{font}\\fs{}", (f.size.to_pt() * 2.0).round().clamp(1.0, 3_276.0) as i64);
        for (on, word) in [
            (f.bold, "\\b"),
            (f.italic, "\\i"),
            (f.strike, "\\strike"),
            (f.double_strike, "\\striked1"),
            (f.small_caps, "\\scaps"),
            (f.all_caps, "\\caps"),
            (f.hidden, "\\v"),
            (f.outline, "\\outl"),
            (f.shadow, "\\shad"),
            (f.kerning, "\\kerning1"),
        ] {
            if on {
                self.out.push_str(word);
            }
        }
        if let Some(word) = underline_word(f.underline.style) {
            self.out.push_str(if f.underline.words_only { "\\ulw" } else { word });
            if let Some(color) = f.underline.color {
                let n = self.color(color);
                let _ = write!(self.out, "\\ulc{n}");
            }
        }
        if let Some(color) = f.color {
            let n = self.color(color);
            let _ = write!(self.out, "\\cf{n}");
        }
        if let Some(color) = f.highlight {
            let n = self.color(color);
            let _ = write!(self.out, "\\chshdng0\\chcbpat{n}");
        }
        match f.position {
            VerticalPosition::Baseline => {}
            VerticalPosition::Superscript => self.out.push_str("\\super"),
            VerticalPosition::Subscript => self.out.push_str("\\sub"),
            VerticalPosition::Custom { raise, .. } => {
                let half_points = (raise * f.size.to_pt() * 2.0).round() as i64;
                let _ = write!(self.out, "\\{}{}", if half_points < 0 { "dn" } else { "up" }, half_points.unsigned_abs());
            }
        }
        if f.spacing.0 != 0 {
            let _ = write!(self.out, "\\expndtw{}", twips(f.spacing));
        }
        if f.scale != 1.0 {
            let _ = write!(self.out, "\\charscalex{}", (f.scale * 100.0).round() as i64);
        }
        self.language(&f.language.0);
    }

    /// What a character style changes.
    pub(super) fn style_changes(&mut self, props: &CharProps, resolved: &CharFormat) {
        if props.font.is_some() {
            let n = self.font(&resolved.font);
            let _ = write!(self.out, "\\f{n}");
        }
        if props.size.is_some() {
            let _ = write!(self.out, "\\fs{}", (resolved.size.to_pt() * 2.0).round() as i64);
        }
        for (set, on, word) in
            [(props.bold, resolved.bold, "b"), (props.italic, resolved.italic, "i"), (props.strike, resolved.strike, "strike")]
        {
            if set.is_some() {
                let _ = write!(self.out, "\\{word}{}", if on { "" } else { "0" });
            }
        }
        if let Some(word) = props.underline.and_then(|u| underline_word(u.style)) {
            self.out.push_str(word);
        }
        if let Some(Some(color)) = props.color {
            let n = self.color(color);
            let _ = write!(self.out, "\\cf{n}");
        }
        match props.position {
            Some(VerticalPosition::Superscript) => self.out.push_str("\\super"),
            Some(VerticalPosition::Subscript) => self.out.push_str("\\sub"),
            _ => {}
        }
    }

    /// Writes the bookmarks and comment ends placed before `limit`.
    fn events_before(&mut self, events: &mut Peekable<std::vec::IntoIter<(usize, Event<'a>)>>, limit: usize) {
        while let Some((_, event)) = events.next_if(|e| e.0 < limit) {
            match event {
                Event::Bookmark(word, name) => {
                    let _ = write!(self.out, "{{\\*\\{word} ");
                    escape(name, &mut self.out);
                    self.out.push('}');
                }
                Event::CommentStart(id) => {
                    let _ = write!(self.out, "{{\\*\\atrfstart {}}}", id.0);
                }
                Event::Comment(id, ranged) => self.comment(id, ranged),
            }
        }
    }

    fn comment(&mut self, id: CommentId, ranged: bool) {
        let Some(comment) = self.doc.comments.get(&id).filter(|_| !self.notes_open && self.comments < 10_000) else { return };
        self.comments += 1;
        if ranged {
            let _ = write!(self.out, "{{\\*\\atrfend {}}}", id.0);
        }
        self.out.push_str("{\\*\\atnid ");
        escape(&comment.initials, &mut self.out);
        self.out.push_str("}{\\*\\atnauthor ");
        escape(&comment.author, &mut self.out);
        self.out.push_str("}\\chatn{\\*\\annotation");
        if ranged {
            let _ = write!(self.out, "{{\\*\\atnref {}}}", id.0);
        }
        self.sub_story(&comment.blocks);
        self.out.push('}');
    }

    /// Writes a note's blocks inside its group.
    fn sub_story(&mut self, blocks: &'a [Arc<rt_document::Block>]) {
        let (open, numbering, frames) = (self.notes_open, std::mem::take(&mut self.numbering), std::mem::take(&mut self.frames));
        self.notes_open = true;
        self.blocks(&blocks.iter().collect::<Vec<_>>(), Place { depth: 0 }, true);
        (self.notes_open, self.numbering, self.frames) = (open, numbering, frames);
    }

    pub(super) fn content(&mut self, p: &'a Paragraph) {
        let mut link: Option<&str> = None;
        let mut events = events(p).into_iter().peekable();
        for segment in walk::segments(p) {
            let target = segment.link.filter(|(url, _)| safe_url(url).is_some());
            let url = target.map(|t| t.0);
            if url != link && link.is_some() {
                self.out.push_str("}}}");
            }
            self.events_before(&mut events, segment.start + 1);
            if url != link {
                if let Some((url, title)) = target {
                    self.link_start(url, title);
                }
                link = url;
            }
            self.segment(p, &segment);
        }
        if link.is_some() {
            self.out.push_str("}}}");
        }
        self.events_before(&mut events, usize::MAX);
    }

    /// Opens the field, its result and a group for the runs.
    fn link_start(&mut self, url: &str, title: &str) {
        let quoted = |text: &str| text.replace('\\', "\\\\").replace('"', "%22");
        let instruction = match url.strip_prefix('#') {
            Some(anchor) => format!("HYPERLINK \\l \"{}\"", quoted(anchor)),
            None => format!("HYPERLINK \"{}\"", quoted(url)),
        };
        let tip = if title.is_empty() { String::new() } else { format!(" \\o \"{}\"", quoted(title)) };
        self.out.push_str("{\\field{\\*\\fldinst ");
        escape(&(instruction + &tip), &mut self.out);
        self.out.push_str("}{\\fldrslt{");
    }

    fn segment(&mut self, p: &Paragraph, segment: &Segment<'a>) {
        if let Piece::Object(Inline::Note(id)) = segment.piece {
            return self.note(p, segment, *id);
        }
        let format = self.doc.char_format(p, segment.run);
        self.out.push_str("{\\plain");
        if let Some(n) = segment.run.style.as_ref().and_then(|s| self.styles.get(s)) {
            let _ = write!(self.out, "\\cs{n}");
        }
        self.char_format(&format);
        if let Some(revision) = segment.revision {
            let author = match self.authors.iter().position(|a| *a == revision.author) {
                Some(i) => i,
                None => {
                    self.authors.push(revision.author.clone());
                    self.authors.len() - 1
                }
            };
            match revision.kind {
                RevisionKind::Insertion => {
                    let _ = write!(self.out, "\\revised\\revauth{author}");
                }
                RevisionKind::Deletion => {
                    let _ = write!(self.out, "\\deleted\\revauthdel{author}");
                }
                RevisionKind::Format(..) => {}
            }
        }
        self.out.push(' ');
        match segment.piece {
            Piece::Text(text) => escape(text, &mut self.out),
            Piece::Object(inline) => self.inline(inline),
        }
        self.out.push('}');
    }

    fn inline(&mut self, inline: &'a Inline) {
        match inline {
            Inline::Drawing(drawing) => self.drawing(drawing, 0),
            Inline::Field(field) => match instruction(field) {
                Some(code) => {
                    self.out.push_str("{\\field{\\*\\fldinst ");
                    escape(&code, &mut self.out);
                    self.out.push_str("}{\\fldrslt ");
                    escape(&field.result, &mut self.out);
                    self.out.push_str("}}");
                }
                None => escape(&field.result, &mut self.out),
            },
            Inline::Unknown { fallback, .. } => escape(fallback, &mut self.out),
            Inline::PageBreak => self.out.push_str("\\page "),
            Inline::ColumnBreak => self.out.push_str("\\column "),
            Inline::Note(_) => {}
        }
    }

    fn note(&mut self, p: &Paragraph, segment: &Segment<'_>, id: NoteId) {
        // A note cannot hold another one.
        let Some(note) = self.doc.notes.get(&id).filter(|_| !self.notes_open) else { return };
        let mut format = self.doc.char_format(p, segment.run);
        format.position = VerticalPosition::Superscript;
        self.out.push_str("{\\plain");
        self.char_format(&format);
        self.out.push_str("\\chftn{\\footnote");
        if note.kind == NoteKind::Endnote {
            self.out.push_str("\\ftnalt");
        }
        self.out.push_str("{\\super\\chftn}{ }");
        self.sub_story(&note.blocks);
        self.out.push_str("}}");
    }

    fn drawing(&mut self, drawing: &'a Drawing, depth: usize) {
        match &drawing.kind {
            DrawingKind::Image { media, .. } => {
                let media = self.doc.media.get(media);
                let kind = media.and_then(|m| match m.mime.as_str() {
                    "image/png" => Some("pngblip"),
                    "image/jpeg" => Some("jpegblip"),
                    "image/x-emf" => Some("emfblip"),
                    "image/x-wmf" => Some("wmetafile8"),
                    _ => None,
                });
                let (Some(media), Some(kind)) = (media, kind) else {
                    return escape(&drawing.description, &mut self.out);
                };
                let size = drawing.size;
                self.out.push_str("{\\*\\shppict{\\pict");
                if !drawing.description.is_empty() {
                    self.out.push_str("{\\*\\picprop{\\sp{\\sn wzDescription}{\\sv ");
                    escape(&drawing.description, &mut self.out);
                    self.out.push_str("}}}");
                }
                let natural = crate::build::image_size(&media.bytes).unwrap_or(size);
                let _ = writeln!(
                    self.out,
                    "\\picw{}\\pich{}\\picwgoal{}\\pichgoal{}\\{kind}",
                    natural.width.to_px().round() as i64,
                    natural.height.to_px().round() as i64,
                    twips(size.width),
                    twips(size.height),
                );
                for line in media.bytes.chunks(64) {
                    for byte in line {
                        let _ = write!(self.out, "{byte:02x}");
                    }
                    self.out.push('\n');
                }
                self.out.push_str("}}");
            }
            DrawingKind::Shape(shape) => self.frames.push(&shape.blocks),
            DrawingKind::TextFrame { blocks, .. } => self.frames.push(blocks),
            DrawingKind::Group(children) if depth < 8 => children.iter().for_each(|(_, d)| self.drawing(d, depth + 1)),
            DrawingKind::Group(_) => {}
        }
    }
}
