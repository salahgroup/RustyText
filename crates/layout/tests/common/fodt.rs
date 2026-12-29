//! A minimal flat OpenDocument writer, enough to give LibreOffice the documents of the tests.
//! Every format is written resolved, so that no style default of either side matters.

use rt_core::Length;
use rt_document::*;
use std::fmt::Write;
use std::sync::Arc;

const NS: &str = concat!(
    r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" "#,
    r#"xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" "#,
    r#"xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" "#,
    r#"xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" "#,
    r#"xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" "#,
    r#"xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" "#,
    r#"xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" "#,
    r#"office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.text""#
);

#[derive(Default)]
pub(super) struct Writer {
    pub(super) styles: String,
    fonts: Vec<String>,
    next: usize,
}

pub(super) fn pt(v: Length) -> String {
    format!("{:.3}pt", v.to_pt())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// OpenDocument puts the border inside the margins, the model outside the indents.
fn room(b: Option<Border>) -> rt_core::Length {
    b.map_or(rt_core::Length::ZERO, |b| b.width + b.padding)
}

pub(super) fn border(b: Option<Border>) -> String {
    match b {
        Some(b) if b.style != BorderStyle::None => {
            format!("{} solid #{}", pt(b.width), b.color.unwrap_or(rt_core::Color::BLACK).to_hex())
        }
        _ => "none".into(),
    }
}

impl Writer {
    pub(super) fn name(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{}", self.next)
    }

    fn text_props(&mut self, f: &CharFormat) -> String {
        if !self.fonts.contains(&f.font) {
            self.fonts.push(f.font.clone());
        }
        let mut out = format!(
            r#"style:font-name="{0}" fo:font-size="{1}" fo:font-weight="{2}" fo:font-style="{3}""#,
            escape(&f.font),
            pt(f.size),
            if f.bold { "bold" } else { "normal" },
            if f.italic { "italic" } else { "normal" },
        );
        let _ = write!(out, r#" style:font-name-complex="{0}" style:font-size-complex="{1}""#, escape(&f.font), pt(f.size));
        let _ = write!(out, r#" style:letter-kerning="{}""#, f.kerning);
        if f.underline.style != UnderlineStyle::None {
            out.push_str(r#" style:text-underline-style="solid""#);
        }
        if f.small_caps {
            out.push_str(r#" fo:font-variant="small-caps""#);
        }
        if f.all_caps {
            out.push_str(r#" fo:text-transform="uppercase""#);
        }
        match f.position {
            VerticalPosition::Superscript => out.push_str(r#" style:text-position="super 58%""#),
            VerticalPosition::Subscript => out.push_str(r#" style:text-position="sub 58%""#),
            _ => {}
        }
        if f.spacing != Length::ZERO {
            let _ = write!(out, r#" fo:letter-spacing="{}""#, pt(f.spacing));
        }
        let _ = write!(out, r#" fo:language="{}""#, f.language.0.split('-').next().unwrap_or("en"));
        out
    }

    fn paragraph_style(&mut self, doc: &Document, p: &Paragraph, extra: &str) -> String {
        let f = doc.para_format(p);
        let name = self.name("P");
        let align = match f.alignment {
            Alignment::Start => "start",
            Alignment::Center => "center",
            Alignment::End => "end",
            Alignment::Justify | Alignment::Distribute => "justify",
        };
        let mut props = format!(
            r#"fo:margin-left="{}" fo:margin-right="{}" fo:text-indent="{}" fo:margin-top="{}" fo:margin-bottom="{}" fo:text-align="{align}" fo:widows="{}" fo:orphans="{}""#,
            pt(f.indent_start - room(f.borders.start)),
            pt(f.indent_end - room(f.borders.end)),
            pt(f.indent_first),
            pt(f.space_before),
            pt(f.space_after),
            f.widows,
            f.orphans
        );
        let _ = match f.line_spacing {
            LineSpacing::Proportional(v) => write!(props, r#" fo:line-height="{:.0}%""#, v * 100.0),
            LineSpacing::Exact(h) => write!(props, r#" fo:line-height="{}""#, pt(h)),
            LineSpacing::AtLeast(h) => write!(props, r#" style:line-height-at-least="{}""#, pt(h)),
        };
        if f.contextual_spacing {
            props.push_str(r#" style:contextual-spacing="true""#);
        }
        if f.keep_with_next {
            props.push_str(r#" fo:keep-with-next="always""#);
        }
        if f.keep_together {
            props.push_str(r#" fo:keep-together="always""#);
        }
        if f.page_break_before {
            props.push_str(r#" fo:break-before="page""#);
        }
        if f.right_to_left {
            props.push_str(r#" style:writing-mode="rl-tb""#);
        }
        if f.borders != Borders::default() {
            let b = f.borders;
            let padding = b.top.or(b.bottom).or(b.start).map_or(Length::ZERO, |b| b.padding);
            let _ = write!(
                props,
                r#" fo:border-top="{}" fo:border-bottom="{}" fo:border-left="{}" fo:border-right="{}" fo:padding="{}""#,
                border(b.top),
                border(b.bottom),
                border(b.start),
                border(b.end),
                pt(padding)
            );
        }
        if let Some(fill) = f.shading.fill {
            let _ = write!(props, r##" fo:background-color="#{}""##, fill.to_hex());
        }
        let mut children = String::new();
        if !f.tabs.is_empty() {
            children.push_str("<style:tab-stops>");
            for t in &f.tabs {
                let kind = match t.align {
                    TabAlign::End => r#" style:type="right""#,
                    TabAlign::Center => r#" style:type="center""#,
                    TabAlign::Decimal => r#" style:type="char" style:char=".""#,
                    _ => "",
                };
                let leader = match t.leader {
                    TabLeader::Dots => r#" style:leader-style="dotted" style:leader-text=".""#,
                    _ => "",
                };
                let _ = write!(children, r#"<style:tab-stop style:position="{}"{kind}{leader}/>"#, pt(t.position));
            }
            children.push_str("</style:tab-stops>");
        }
        if let Some(cap) = f.drop_cap {
            let _ = write!(
                children,
                r#"<style:drop-cap style:lines="{}" style:length="{}" style:distance="{}"/>"#,
                cap.lines,
                cap.chars,
                pt(cap.distance)
            );
        }
        let text = self.text_props(&doc.mark_format(p));
        let _ = write!(
            self.styles,
            r#"<style:style style:name="{name}" style:family="paragraph" {extra}><style:paragraph-properties {props}>{children}</style:paragraph-properties><style:text-properties {text}/></style:style>"#
        );
        name
    }

    fn content(&mut self, doc: &Document, p: &Paragraph) -> String {
        let mut out = String::new();
        let mut inline = 0;
        for (range, run) in p.runs_with_ranges() {
            let props = self.text_props(&doc.char_format(p, run));
            let name = self.name("T");
            let _ = write!(
                self.styles,
                r#"<style:style style:name="{name}" style:family="text"><style:text-properties {props}/></style:style>"#
            );
            let _ = write!(out, r#"<text:span text:style-name="{name}">"#);
            let mut space = false;
            for c in p.text.get(range).unwrap_or_default().chars() {
                match c {
                    ' ' if space => out.push_str("<text:s/>"),
                    '\t' => out.push_str("<text:tab/>"),
                    '\u{2028}' => out.push_str("<text:line-break/>"),
                    OBJECT => {
                        out.push_str(&self.inline(doc, p.inlines.get(inline)));
                        inline += 1;
                    }
                    c => out.push_str(&escape(&c.to_string())),
                }
                space = c == ' ';
            }
            out.push_str("</text:span>");
        }
        out
    }

    fn inline(&mut self, doc: &Document, inline: Option<&Inline>) -> String {
        match inline {
            Some(Inline::Field(f)) => match f.kind {
                FieldKind::PageNumber { .. } => r#"<text:page-number text:select-page="current">1</text:page-number>"#.into(),
                FieldKind::PageCount => "<text:page-count>1</text:page-count>".into(),
                _ => escape(&f.result),
            },
            Some(Inline::Note(id)) => {
                let Some(note) = doc.notes.get(id) else { return String::new() };
                let class = if note.kind == NoteKind::Footnote { "footnote" } else { "endnote" };
                let body = self.blocks(doc, &note.blocks, None);
                format!(
                    r#"<text:note text:note-class="{class}"><text:note-citation>{}</text:note-citation><text:note-body>{body}</text:note-body></text:note>"#,
                    id.0
                )
            }
            Some(Inline::Drawing(d)) => self.drawing(doc, d),
            _ => String::new(),
        }
    }

    fn drawing(&mut self, doc: &Document, d: &Drawing) -> String {
        let DrawingKind::Image { media, .. } = &d.kind else { return String::new() };
        let Some(media) = doc.media.get(media) else { return String::new() };
        let name = self.name("fr");
        let (anchor, place, props) = match &d.anchor {
            Anchor::Inline => ("as-char", String::new(), r#"style:vertical-pos="top" style:vertical-rel="baseline""#.to_owned()),
            Anchor::Floating { horizontal, vertical, wrap, distance, .. } => {
                let x = match horizontal.1 {
                    HorizontalAlign::Offset(o) => o,
                    _ => Length::ZERO,
                };
                let y = match vertical.1 {
                    VerticalAlign::Offset(o) => o,
                    _ => Length::ZERO,
                };
                let wrap = match wrap {
                    Wrap::None => "run-through",
                    Wrap::TopAndBottom => "none",
                    _ => "biggest",
                };
                (
                    "paragraph",
                    format!(r#" svg:x="{}" svg:y="{}""#, pt(x), pt(y)),
                    format!(
                        r#"style:wrap="{wrap}" style:number-wrapped-paragraphs="no-limit" style:horizontal-pos="from-left" style:horizontal-rel="paragraph" style:vertical-pos="from-top" style:vertical-rel="paragraph" fo:margin-left="{}" fo:margin-right="{}" fo:margin-top="{}" fo:margin-bottom="{}""#,
                        pt(distance.left),
                        pt(distance.right),
                        pt(distance.top),
                        pt(distance.bottom)
                    ),
                )
            }
        };
        let _ = write!(
            self.styles,
            r#"<style:style style:name="{name}" style:family="graphic"><style:graphic-properties {props} fo:border="none" fo:padding="0pt"/></style:style>"#
        );
        format!(
            r#"<draw:frame draw:style-name="{name}" text:anchor-type="{anchor}"{place} svg:width="{}" svg:height="{}"><draw:image><office:binary-data>{}</office:binary-data></draw:image></draw:frame>"#,
            pt(d.size.width),
            pt(d.size.height),
            base64(&media.bytes)
        )
    }

    /// `master` names the master page the first block starts.
    pub(super) fn blocks(&mut self, doc: &Document, blocks: &[Arc<Block>], mut master: Option<String>) -> String {
        let mut out = String::new();
        for block in blocks {
            let extra = master.take().map_or_else(String::new, |m| format!(r#"style:master-page-name="{m}""#));
            match &**block {
                Block::Paragraph(p) => {
                    let style = self.paragraph_style(doc, p, &extra);
                    let body = format!(r#"<text:p text:style-name="{style}">{}</text:p>"#, self.content(doc, p));
                    match doc.list_of(p) {
                        Some(list) => {
                            let depth = usize::from(list.level) + 1;
                            let id = list.list.0;
                            let open = format!(r#"<text:list text:style-name="L{id}" text:continue-numbering="true"><text:list-item>"#);
                            let inner = "<text:list><text:list-item>".repeat(depth - 1);
                            let close = "</text:list-item></text:list>".repeat(depth);
                            let _ = write!(out, "{open}{inner}{body}{close}");
                        }
                        None => out.push_str(&body),
                    }
                }
                Block::Table(t) => out.push_str(&self.table(doc, t, &extra)),
            }
        }
        out
    }

    fn list_styles(&mut self, doc: &Document) {
        for (id, list) in doc.lists.iter() {
            let _ = write!(self.styles, r#"<text:list-style style:name="L{}">"#, id.0);
            for (i, level) in list.levels.iter().enumerate() {
                let left = level.para.indent_start.unwrap_or_default();
                let first = level.para.indent_first.unwrap_or_default();
                let align = format!(
                    r#"<style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="{0}" fo:margin-left="{0}" fo:text-indent="{1}"/></style:list-level-properties>"#,
                    pt(left),
                    pt(first)
                );
                let _ = match &level.marker {
                    Marker::Bullet(b) => write!(
                        self.styles,
                        r#"<text:list-level-style-bullet text:level="{}" text:bullet-char="{}">{align}</text:list-level-style-bullet>"#,
                        i + 1,
                        escape(b)
                    ),
                    Marker::Number { format, template } => {
                        let kind = match format {
                            NumberFormat::LowerLetter => "a",
                            NumberFormat::UpperLetter => "A",
                            NumberFormat::LowerRoman => "i",
                            NumberFormat::UpperRoman => "I",
                            _ => "1",
                        };
                        let suffix = template.split(&format!("%{}", i + 1)).nth(1).unwrap_or_default();
                        write!(
                            self.styles,
                            r#"<text:list-level-style-number text:level="{}" style:num-format="{kind}" style:num-suffix="{}" text:start-value="{}">{align}</text:list-level-style-number>"#,
                            i + 1,
                            escape(suffix),
                            level.start
                        )
                    }
                    Marker::None => Ok(()),
                };
            }
            self.styles.push_str("</text:list-style>");
        }
    }
}

pub fn write(doc: &Document) -> String {
    let mut w = Writer::default();
    w.list_styles(doc);
    let mut layouts = String::new();
    let mut masters = String::new();
    let mut body = String::new();
    for (i, section) in doc.sections.iter().enumerate() {
        let s = &section.page;
        let name = if i == 0 { "Standard".to_owned() } else { format!("Master{i}") };
        let header = s.header.default.as_ref().filter(|b| !b.is_empty());
        let footer = s.footer.default.as_ref().filter(|b| !b.is_empty());
        // The margins of ODF stop at the header; ours reach the body.
        let top = if header.is_some() { s.header_distance } else { s.margins.top };
        let bottom = if footer.is_some() { s.footer_distance } else { s.margins.bottom };
        let mut styles = String::new();
        if header.is_some() {
            let _ = write!(
                styles,
                r#"<style:header-style><style:header-footer-properties fo:min-height="{}" fo:margin-bottom="0pt"/></style:header-style>"#,
                pt(s.margins.top - s.header_distance)
            );
        }
        if footer.is_some() {
            let _ = write!(
                styles,
                r#"<style:footer-style><style:header-footer-properties fo:min-height="{}" fo:margin-top="0pt"/></style:footer-style>"#,
                pt(s.margins.bottom - s.footer_distance)
            );
        }
        let columns = if s.columns.count > 1 {
            format!(r#"<style:columns fo:column-count="{}" fo:column-gap="{}"/>"#, s.columns.count, pt(s.columns.gap))
        } else {
            String::new()
        };
        let _ = write!(
            layouts,
            r#"<style:page-layout style:name="pl{i}"><style:page-layout-properties fo:page-width="{}" fo:page-height="{}" fo:margin-top="{}" fo:margin-bottom="{}" fo:margin-left="{}" fo:margin-right="{}">{columns}</style:page-layout-properties>{styles}</style:page-layout>"#,
            pt(s.size.width),
            pt(s.size.height),
            pt(top),
            pt(bottom),
            pt(s.margins.left),
            pt(s.margins.right)
        );
        let _ = write!(masters, r#"<style:master-page style:name="{name}" style:page-layout-name="pl{i}">"#);
        if let Some(blocks) = header {
            let _ = write!(masters, "<style:header>{}</style:header>", w.blocks(doc, blocks, None));
        }
        if let Some(blocks) = footer {
            let _ = write!(masters, "<style:footer>{}</style:footer>", w.blocks(doc, blocks, None));
        }
        masters.push_str("</style:master-page>");
        body.push_str(&w.blocks(doc, &section.blocks, (i > 0).then_some(name)));
    }
    let fonts: String =
        w.fonts.iter().map(|f| format!(r#"<style:font-face style:name="{0}" svg:font-family="'{0}'"/>"#, escape(f))).collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document {NS}><office:font-face-decls>{fonts}</office:font-face-decls><office:styles/><office:automatic-styles>{layouts}{}</office:automatic-styles><office:master-styles>{masters}</office:master-styles><office:body><office:text>{body}</office:text></office:body></office:document>"#,
        w.styles
    )
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().chain([&0, &0]).take(3).fold(0u32, |n, &b| n << 8 | u32::from(b));
        for i in 0..4 {
            out.push(if i <= chunk.len() { char::from(ABC[(n >> (18 - 6 * i) & 63) as usize]) } else { '=' });
        }
    }
    out
}
