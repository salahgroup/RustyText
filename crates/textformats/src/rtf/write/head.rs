//! Font, colour, style and list tables, written once the body has said what they hold.

use super::{Writer, escape, twips};
use crate::rtf::props::language_number;
use rt_document::{ListId, ListLevel, Marker, NumberFormat, Paragraph, Run, StyleKind};
use std::fmt::Write;

impl Writer<'_> {
    pub(super) fn head(&mut self) -> String {
        // Styles and lists add fonts and colours, so they come first.
        let styles = self.style_table();
        let lists = self.list_tables();
        let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1\n{\\fonttbl");
        for (i, font) in self.fonts.iter().enumerate() {
            let _ = write!(out, "{{\\f{i}\\fnil ");
            escape(&font.replace(';', ""), &mut out);
            out.push_str(";}");
        }
        out.push_str("}\n{\\colortbl;");
        for c in &self.colors {
            let _ = write!(out, "\\red{}\\green{}\\blue{};", c.r, c.g, c.b);
        }
        out.push_str("}\n");
        out.push_str(&styles);
        out.push_str(&lists);
        if self.authors.len() > 1 {
            out.push_str("{\\*\\revtbl");
            for author in &self.authors {
                out.push('{');
                escape(&author.replace(';', ""), &mut out);
                out.push_str(";}");
            }
            out.push_str("}\n");
        }
        self.info(&mut out);
        out
    }

    fn info(&self, out: &mut String) {
        let meta = &self.doc.meta;
        out.push_str("{\\info");
        let keywords = meta.keywords.join(", ");
        for (word, value) in [
            ("title", &meta.title),
            ("subject", &meta.subject),
            ("author", &meta.author),
            ("keywords", &keywords),
            ("doccomm", &meta.description),
        ] {
            if !value.is_empty() {
                let _ = write!(out, "{{\\{word} ");
                escape(value, out);
                out.push('}');
            }
        }
        out.push_str("}\n");
        if let Some(section) = self.doc.sections.first() {
            let page = &section.page;
            let _ = write!(
                out,
                "\\paperw{}\\paperh{}\\margl{}\\margr{}\\margt{}\\margb{}\\deftab{}",
                twips(page.size.width),
                twips(page.size.height),
                twips(page.margins.left),
                twips(page.margins.right),
                twips(page.margins.top),
                twips(page.margins.bottom),
                twips(self.doc.settings.default_tab),
            );
        }
        if self.doc.settings.even_odd_headers {
            out.push_str("\\facingp");
        }
        if self.doc.settings.hyphenate {
            out.push_str("\\hyphauto1");
        }
        out.push('\n');
    }

    fn style_table(&mut self) -> String {
        let outside = std::mem::take(&mut self.out);
        self.out.push_str("{\\stylesheet\n");
        let mut ordered: Vec<_> = self.styles.iter().map(|(id, &n)| (n, id.clone())).collect();
        ordered.sort();
        for (number, id) in ordered {
            let Some(style) = self.doc.styles.styles.get(&id) else { continue };
            let based_on = style.based_on.as_ref().and_then(|b| self.styles.get(b)).copied();
            match style.kind {
                StyleKind::Paragraph => {
                    let probe = Paragraph { style: id.clone(), ..Paragraph::default() };
                    let _ = write!(self.out, "{{\\s{number}");
                    let format = self.doc.para_format(&probe);
                    self.para_format(&format, false);
                    let chars = self.doc.mark_format(&probe);
                    self.char_format(&chars);
                }
                StyleKind::Character => {
                    let _ = write!(self.out, "{{\\*\\cs{number}\\additive");
                    let probe = Run { len: 0, style: Some(id.clone()), props: Default::default() };
                    let chars = self.doc.char_format(&Paragraph::default(), &probe);
                    self.style_changes(&style.char, &chars);
                }
                StyleKind::Table => continue,
            }
            if let Some(base) = based_on {
                let _ = write!(self.out, "\\sbasedon{base}");
            }
            if let Some(next) = style.next.as_ref().and_then(|n| self.styles.get(n)) {
                let _ = write!(self.out, "\\snext{next}");
            }
            self.out.push(' ');
            escape(&style.name.replace(';', ""), &mut self.out);
            self.out.push_str(";}\n");
        }
        self.out.push_str("}\n");
        std::mem::replace(&mut self.out, outside)
    }

    fn list_tables(&mut self) -> String {
        if self.lists.is_empty() {
            return String::new();
        }
        let outside = std::mem::take(&mut self.out);
        self.out.push_str("{\\*\\listtable\n");
        let lists: Vec<(ListId, usize)> = self.lists.iter().map(|(&id, &n)| (id, n)).collect();
        for &(id, number) in &lists {
            let Some(def) = self.doc.lists.get(&id) else { continue };
            let _ = write!(self.out, "{{\\list\\listtemplateid{number}");
            for level in def.levels.iter().take(9) {
                self.list_level(level);
            }
            let _ = writeln!(self.out, "\\listid{number}}}");
        }
        self.out.push_str("}\n{\\*\\listoverridetable");
        for &(_, number) in &lists {
            let _ = write!(self.out, "{{\\listoverride\\listid{number}\\listoverridecount0\\ls{number}}}");
        }
        for (i, (id, level, start)) in self.restarts.clone().into_iter().enumerate() {
            let Some(&list) = self.lists.get(&id) else { continue };
            let _ = write!(self.out, "{{\\listoverride\\listid{list}\\listoverridecount9");
            for at in 0..9 {
                match at == level {
                    true => {
                        let _ = write!(self.out, "{{\\lfolevel\\listoverridestartat\\levelstartat{start}}}");
                    }
                    false => self.out.push_str("{\\lfolevel}"),
                }
            }
            let _ = write!(self.out, "\\ls{}}}", self.lists.len() + i + 1);
        }
        self.out.push_str("}\n");
        std::mem::replace(&mut self.out, outside)
    }

    fn list_level(&mut self, level: &ListLevel) {
        let (kind, text): (u8, Vec<char>) = match &level.marker {
            Marker::None => (255, Vec::new()),
            Marker::Bullet(b) => (23, b.chars().take(8).collect()),
            Marker::Number { format, template } => {
                let kind = match format {
                    NumberFormat::Decimal => 0,
                    NumberFormat::UpperRoman => 1,
                    NumberFormat::LowerRoman => 2,
                    NumberFormat::UpperLetter => 3,
                    NumberFormat::LowerLetter => 4,
                    NumberFormat::Ordinal => 5,
                    NumberFormat::DecimalZero => 22,
                    NumberFormat::None => 255,
                };
                let mut chars = Vec::new();
                let mut rest = template.chars().take(32).peekable();
                while let Some(c) = rest.next() {
                    let digit = rest.peek().and_then(|d| d.to_digit(10)).filter(|d| c == '%' && (1..=9).contains(d));
                    match digit {
                        Some(d) => {
                            rest.next();
                            chars.push(char::from((d - 1) as u8));
                        }
                        None => chars.push(c),
                    }
                }
                (kind, chars)
            }
        };
        let _ = write!(
            self.out,
            "{{\\listlevel\\levelnfc{kind}\\leveljc0\\levelfollow0\\levelstartat{}{{\\leveltext\\'{:02x}",
            level.start,
            text.len()
        );
        let mut positions = Vec::new();
        for (i, &c) in text.iter().enumerate() {
            if u32::from(c) < 9 {
                let _ = write!(self.out, "\\'{:02x}", u32::from(c));
                positions.push(i + 1);
            } else {
                escape(c.encode_utf8(&mut [0; 4]), &mut self.out);
            }
        }
        self.out.push_str(";}{\\levelnumbers");
        for at in positions {
            let _ = write!(self.out, "\\'{at:02x}");
        }
        self.out.push_str(";}");
        let para = &level.para;
        if let Some(first) = para.indent_first {
            let _ = write!(self.out, "\\fi{}", twips(first));
        }
        if let Some(start) = para.indent_start {
            let _ = write!(self.out, "\\li{}", twips(start));
        }
        self.out.push('}');
    }

    pub(super) fn language(&mut self, tag: &str) {
        if let Some(n) = language_number(tag) {
            let _ = write!(self.out, "\\lang{n}");
        }
    }
}
