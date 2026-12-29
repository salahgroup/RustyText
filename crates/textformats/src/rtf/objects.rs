//! Pictures, fields, bookmarks and the other things read from a group of their own.

use super::read::{Dest, Reader};
use crate::build;
use crate::html::safe_url;
use rt_core::{Length, Size};
use rt_document::{Field as DocField, FieldKind, Inline, Mark, MarkKind, NumberFormat};

/// Largest picture accepted.
const MAX_PICTURE: usize = 64 << 20;

pub(super) struct Picture {
    pub data: Vec<u8>,
    /// First digit of a byte still waiting for the second.
    half: Option<u8>,
    pub mime: &'static str,
    pub width: Length,
    pub height: Length,
    pub scale_x: i32,
    pub scale_y: i32,
    pub description: String,
}

impl Default for Picture {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            half: None,
            mime: "",
            width: Length::ZERO,
            height: Length::ZERO,
            scale_x: 100,
            scale_y: 100,
            description: String::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct Field {
    instruction: String,
    /// Paragraph number and offset where the result starts.
    start: Option<(usize, usize)>,
}

/// The words of a field instruction, quoted ones kept whole.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// The `\@` picture of a date or time field.
fn picture_switch(words: &[String], fallback: &str) -> String {
    words.iter().skip_while(|w| *w != "\\@").nth(1).cloned().unwrap_or_else(|| fallback.to_owned())
}

fn field_kind(words: &[String]) -> Option<FieldKind> {
    Some(match words.first()?.to_ascii_uppercase().as_str() {
        "PAGE" => {
            let format = words.iter().find_map(|w| match w.as_str() {
                "roman" => Some(NumberFormat::LowerRoman),
                "ROMAN" => Some(NumberFormat::UpperRoman),
                _ => None,
            });
            FieldKind::PageNumber { format, offset: 0 }
        }
        "NUMPAGES" => FieldKind::PageCount,
        "DATE" => FieldKind::Date { format: picture_switch(words, "dd/MM/yyyy"), fixed: false },
        "TIME" => FieldKind::Time { format: picture_switch(words, "HH:mm"), fixed: false },
        "AUTHOR" => FieldKind::Author,
        "TITLE" => FieldKind::Title,
        "SUBJECT" => FieldKind::Subject,
        "FILENAME" => FieldKind::FileName { with_path: words.iter().any(|w| w == "\\p") },
        "REF" | "PAGEREF" => FieldKind::Reference { bookmark: words.get(1)?.clone(), page: words.first()?.eq_ignore_ascii_case("PAGEREF") },
        _ => return None,
    })
}

/// The address of a `HYPERLINK` instruction.
fn link_target(words: &[String]) -> Option<(String, String)> {
    if !words.first()?.eq_ignore_ascii_case("HYPERLINK") {
        return None;
    }
    let (mut url, mut anchor, mut title) = (String::new(), String::new(), String::new());
    let mut rest = words.iter().skip(1);
    while let Some(word) = rest.next() {
        match word.as_str() {
            "\\l" => anchor = rest.next().cloned().unwrap_or_default(),
            "\\o" => title = rest.next().cloned().unwrap_or_default(),
            "\\t" => {
                rest.next();
            }
            w if w.starts_with('\\') => {}
            w if url.is_empty() => url = w.to_owned(),
            _ => {}
        }
    }
    if !anchor.is_empty() {
        url = format!("{url}#{anchor}");
    }
    safe_url(&url).map(|u| (u.to_owned(), title))
}

fn nibble(b: u8) -> Option<u8> {
    char::from(b).to_digit(16).map(|d| d as u8)
}

impl Reader {
    /// Picture data written in hexadecimal.
    pub(super) fn hex(&mut self, text: &[u8]) {
        let Some(picture) = self.pictures.last_mut() else { return };
        for digit in text.iter().copied().filter_map(nibble) {
            match picture.half.take() {
                Some(high) if picture.data.len() < MAX_PICTURE => picture.data.push(high << 4 | digit),
                Some(_) => {}
                None => picture.half = Some(digit),
            }
        }
    }

    pub(super) fn close_picture(&mut self, around: Dest) {
        let Some(picture) = self.pictures.pop() else { return };
        if picture.data.is_empty() || around == Dest::Skip {
            return;
        }
        let known = build::sniff_image(&picture.data).is_some();
        let stored = match known {
            true => build::add_image(&mut self.doc, picture.data),
            false if picture.mime.starts_with("image/x-") => {
                build::add_media(&mut self.doc, picture.mime, picture.data).map(|id| (id, Size::new(picture.width, picture.height)))
            }
            false => None,
        };
        let Some((media, natural)) = stored else { return };
        let goal = |goal: Length, natural: Length, scale: i32| {
            let base = if goal.0 > 0 { goal } else { natural };
            base.scale(f64::from(scale) / 100.0)
        };
        let size = Size::new(goal(picture.width, natural.width, picture.scale_x), goal(picture.height, natural.height, picture.scale_y));
        self.inline(build::image_inline(media, size, &picture.description));
    }

    pub(super) fn field_result(&mut self) {
        self.state.dest = Dest::Text;
        let story = self.story();
        let start = (story.serial, story.para.text.len());
        if let Some(field) = self.fields.last_mut() {
            field.start = Some(start);
        }
    }

    pub(super) fn page_number(&mut self) {
        let field = DocField { kind: FieldKind::PageNumber { format: None, offset: 0 }, result: "1".into() };
        self.inline(Inline::Field(field));
    }

    pub(super) fn close_field(&mut self) {
        let Some(field) = self.fields.pop() else { return };
        let words = words(&field.instruction);
        let story = self.story();
        let end = story.para.text.len();
        let start = match field.start {
            Some((serial, at)) if serial == story.serial => at.min(end),
            Some(_) => 0,
            None => end,
        };
        if let Some((url, title)) = link_target(&words) {
            return build::add_link(&mut story.para, start, &url, &title);
        }
        let Some(kind) = field_kind(&words) else { return };
        // The shown result gives way to the field that computes it.
        let p = &mut story.para;
        let Some(result) = p.text.get(start..).map(|r| r.chars().filter(|&c| c != rt_document::OBJECT).collect::<String>()) else { return };
        if p.text.get(start..).is_some_and(|r| r.contains(rt_document::OBJECT)) {
            return;
        }
        p.text.truncate(start);
        p.normalize();
        self.inline(Inline::Field(DocField { kind, result }));
    }

    /// A group whose text is a name or a value is complete.
    pub(super) fn close_buffer(&mut self, dest: Dest) {
        let text = std::mem::take(&mut self.buffer);
        let text = text.trim_end_matches(';').trim();
        match dest {
            Dest::Info => {
                let meta = &mut self.doc.meta;
                let value = text.to_owned();
                match self.shape_name.as_str() {
                    "title" => meta.title = value,
                    "subject" => meta.subject = value,
                    "author" => meta.author = value,
                    "operator" => meta.last_author = value,
                    "doccomm" => meta.description = value,
                    "keywords" => {
                        meta.keywords = value.split([',', ';']).map(str::trim).filter(|k| !k.is_empty()).map(str::to_owned).collect()
                    }
                    _ => {}
                }
            }
            Dest::Instruction => {
                if let Some(field) = self.fields.last_mut() {
                    field.instruction = text.to_owned();
                }
            }
            Dest::BookmarkStart | Dest::BookmarkEnd => self.bookmark(text, dest == Dest::BookmarkStart),
            Dest::ShapeName => self.shape_name = text.to_owned(),
            Dest::ShapeValue => {
                if let Some(picture) = self.pictures.last_mut().filter(|_| self.shape_name == "wzDescription") {
                    picture.description = text.to_owned();
                }
            }
            Dest::Author => self.comment_author = text.to_owned(),
            Dest::Date => self.comment_initials = text.to_owned(),
            Dest::RangeStart if self.ranges.len() < 10_000 => {
                let story = self.story();
                let at = (story.serial, story.para.text.len());
                self.ranges.insert(text.to_owned(), at);
            }
            Dest::RangeEnd => self.comment_range = Some(text.to_owned()),
            _ => {}
        }
    }

    fn bookmark(&mut self, name: &str, starts: bool) {
        let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
        let p = &mut self.story().para;
        let at = p.text.len();
        let kind = MarkKind::Bookmark { name };
        if starts {
            if p.marks.len() < 10_000 {
                p.marks.push(Mark { range: at..at, kind });
            }
        } else if let Some(mark) = p.marks.iter_mut().rev().take(200).find(|m| m.kind == kind) {
            mark.range.end = at;
        }
    }
}
