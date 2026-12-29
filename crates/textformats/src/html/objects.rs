//! Links, pictures, bookmarks and notes.

use super::css;
use super::read::{Context, Reader, Template};
use crate::build;
use base64::Engine;
use rt_core::{Length, Size};
use rt_document::{Inline, NoteKind, StyleId};
use scraper::ElementRef;

/// Addresses that are safe to keep: no script, no embedded content.
pub(crate) fn safe_url(url: &str) -> Option<&str> {
    let url = url.trim();
    let scheme = url.split_once(':').filter(|(s, _)| !s.contains(['/', '?', '#'])).map(|(s, _)| s.to_ascii_lowercase());
    let allowed = scheme.is_none_or(|s| matches!(s.as_str(), "http" | "https" | "mailto" | "ftp" | "tel" | "file" | "news"));
    (allowed && !url.is_empty() && url.len() <= 8192 && !url.chars().any(char::is_control)).then_some(url)
}

/// Key under which a note's content is found, from a link's target.
fn note_key(href: &str) -> Option<&str> {
    let target = href.rsplit_once('#')?.1;
    let target = target.strip_prefix('_').unwrap_or(target);
    Some(target.strip_suffix("sym").unwrap_or(target))
}

fn note_kind(id: &str, element: ElementRef<'_>) -> Option<NoteKind> {
    let numbered = |prefix: &str| id.strip_prefix(prefix).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let style = element.attr("style").unwrap_or_default();
    if numbered("sdfootnote") || (numbered("ftn") && style.contains("mso-element:footnote")) {
        Some(NoteKind::Footnote)
    } else if numbered("sdendnote") || (numbered("edn") && style.contains("mso-element:endnote")) {
        Some(NoteKind::Endnote)
    } else {
        None
    }
}

pub(crate) fn data_url(url: &str) -> Option<Vec<u8>> {
    let (header, data) = url.strip_prefix("data:")?.split_once(',')?;
    if !header.ends_with(";base64") {
        return None;
    }
    let data: Vec<u8> = data.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=').collect();
    base64::engine::general_purpose::STANDARD_NO_PAD.decode(data).ok()
}

impl<'a> Reader<'a> {
    /// First pass: style sheets, metadata, link targets and note contents.
    pub(super) fn survey(&mut self, root: ElementRef<'a>) {
        for element in root.descendent_elements() {
            match element.value().name() {
                "style" => self.sheet.add(&element.text().collect::<String>()),
                "title" if self.doc.meta.title.is_empty() => self.doc.meta.title = element.text().collect::<String>().trim().to_owned(),
                "meta" => self.meta(element),
                "a" => {
                    if let Some(target) = element.attr("href").and_then(|h| h.strip_prefix('#')) {
                        self.targets.insert(target.to_owned());
                    }
                }
                _ => {}
            }
            if let Some(id) = element.attr("id").filter(|id| note_kind(id, element).is_some()) {
                self.notes.insert(id.to_owned(), element);
            }
        }
    }

    fn meta(&mut self, element: ElementRef<'_>) {
        let (Some(name), Some(content)) = (element.attr("name"), element.attr("content")) else { return };
        let meta = &mut self.doc.meta;
        match name.to_ascii_lowercase().as_str() {
            "author" => meta.author = content.to_owned(),
            "description" => meta.description = content.to_owned(),
            "subject" => meta.subject = content.to_owned(),
            "keywords" => meta.keywords = content.split(',').map(str::trim).filter(|k| !k.is_empty()).map(str::to_owned).collect(),
            _ => {}
        }
    }

    /// Note containers are read where they are called; their back links are not text.
    pub(super) fn note_content_skipped(&self, element: ElementRef<'_>) -> bool {
        if !self.in_note {
            return element.attr("id").is_some_and(|id| self.notes.contains_key(id));
        }
        let back = element.attr("href").is_some_and(|h| h.starts_with("#_ftnref") || h.starts_with("#_ednref"));
        back || element.value().classes().any(|c| matches!(c, "sdfootnotesym" | "sdendnotesym"))
    }

    pub(super) fn bookmark(&mut self, element: ElementRef<'_>) {
        let named = (element.value().name() == "a").then(|| element.attr("name")).flatten();
        let target = element.attr("id").filter(|id| self.targets.contains(*id));
        let ours = |n: &&str| ["_ftn", "_edn", "sdfootnote", "sdendnote"].iter().any(|p| n.starts_with(p));
        let Some(name) = named.or(target).filter(|n| !ours(n)) else {
            return;
        };
        let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
        match self.current.as_mut() {
            Some(p) if p.marks.len() < 10_000 => {
                let at = p.text.len();
                p.marks.push(rt_document::Mark { range: at..at, kind: rt_document::MarkKind::Bookmark { name } });
            }
            None if self.bookmarks.len() < 100 => self.bookmarks.push(name),
            _ => {}
        }
    }

    pub(super) fn anchor(&mut self, element: ElementRef<'a>, mut context: Context, depth: usize) {
        let href = element.attr("href").unwrap_or_default();
        let note = href.starts_with('#').then(|| note_key(href)).flatten().and_then(|key| self.notes.get(key).copied());
        if let Some(content) = note.filter(|_| !self.in_note) {
            return self.note(content, &context, depth);
        }
        if let Some(url) = safe_url(href) {
            let title = element.attr("title").unwrap_or_default().to_owned();
            context.link = Some((url.to_owned(), title));
            if element.attr("data-rt-style").is_none() {
                context.style = Some("Hyperlink".into());
            }
        }
        self.children(element, &context, depth);
    }

    fn note(&mut self, content: ElementRef<'a>, context: &Context, depth: usize) {
        let kind = content.attr("id").and_then(|id| note_kind(id, content)).unwrap_or(NoteKind::Footnote);
        let outer = (std::mem::take(&mut self.blocks), self.current.take(), std::mem::take(&mut self.template));
        let lists = std::mem::take(&mut self.lists);
        self.in_note = true;
        self.template = Template { style: "FootnoteText".into(), ..Template::default() };
        let inside = Context { look: self.look(content, &Default::default()), ..Context::default() };
        self.children(content, &inside, depth);
        self.flush();
        self.in_note = false;
        self.lists = lists;
        let blocks = std::mem::replace(&mut self.blocks, outer.0);
        (self.current, self.template) = (outer.1, outer.2);
        let id = build::add_note(&mut self.doc, kind, blocks);
        let mut mark = context.clone();
        mark.look.chr = Default::default();
        mark.style = Some(StyleId::from("FootnoteReference"));
        self.push_inline(Inline::Note(id), &mark);
    }

    /// LibreOffice marks the page header and footer it exports.
    pub(super) fn page_part(&mut self, element: ElementRef<'a>, footer: bool, context: &Context, depth: usize) {
        self.flush();
        let outer = (std::mem::take(&mut self.blocks), std::mem::take(&mut self.template));
        self.template.style = if footer { "Footer" } else { "Header" }.into();
        let inside = Context { look: self.look(element, &context.look), ..Context::default() };
        self.children(element, &inside, depth);
        self.flush();
        let blocks = build::close_blocks(std::mem::replace(&mut self.blocks, outer.0));
        self.template = outer.1;
        if let Some(section) = self.doc.sections.first_mut() {
            let target = if footer { &mut section.page.footer } else { &mut section.page.header };
            target.default = Some(blocks);
        }
    }

    pub(super) fn image(&mut self, element: ElementRef<'a>, context: &Context) {
        let look = self.look(element, &context.look);
        if look.hidden {
            return;
        }
        let description = element.attr("alt").unwrap_or_default();
        let picture = element.attr("src").and_then(data_url).and_then(|bytes| build::add_image(&mut self.doc, bytes));
        let Some((media, natural)) = picture else {
            return self.text(description, context);
        };
        let side = |css_value: Option<Length>, name| {
            let attribute = element.attr(name).filter(|v| !v.ends_with('%'));
            css_value.or_else(|| attribute.and_then(|v| css::length(v, Length::pt(11.0)))).filter(|l| l.0 > 0)
        };
        let ratio = natural.height.0 as f64 / natural.width.0.max(1) as f64;
        let size = match (side(look.width, "width"), side(look.height, "height")) {
            (Some(w), Some(h)) => Size::new(w, h),
            (Some(w), None) => Size::new(w, w.scale(ratio)),
            (None, Some(h)) => Size::new(h.scale(1.0 / ratio.max(0.001)), h),
            (None, None) => natural,
        };
        self.push_inline(build::image_inline(media, size, description), context);
    }
}
