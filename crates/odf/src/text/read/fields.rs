//! Text fields, and the elements the model cannot hold.

use super::Reader;
use crate::common::chars::clip;
use crate::common::dates;
use crate::common::xml::{Element, Node};
use rt_document::{Field, FieldKind, Inline, NumberFormat};

/// Field elements without a counterpart: their definition is kept as the code.
const CUSTOM: &[&str] = &[
    "text:variable-set",
    "text:variable-get",
    "text:variable-input",
    "text:user-field-get",
    "text:user-field-input",
    "text:user-defined",
    "text:expression",
    "text:conditional-text",
    "text:hidden-text",
    "text:hidden-paragraph",
    "text:placeholder",
    "text:text-input",
    "text:database-display",
    "text:creator",
    "text:creation-date",
    "text:creation-time",
    "text:modification-date",
    "text:modification-time",
    "text:print-date",
    "text:print-time",
    "text:printed-by",
    "text:description",
    "text:keywords",
    "text:editing-cycles",
    "text:editing-duration",
    "text:word-count",
    "text:character-count",
    "text:paragraph-count",
    "text:template-name",
    "text:sheet-name",
    "text:sender-firstname",
    "text:sender-lastname",
    "text:sender-company",
    "text:author-initials",
    "text:note-ref",
];

impl Reader<'_> {
    fn picture(&self, e: &Element, fallback: &str) -> String {
        let name = e.attr("style:data-style-name").unwrap_or_default();
        let language = self.sheet.default_char.language.as_ref().map_or("", |l| l.0.as_str());
        let own = self.auto.get(&("date".into(), name.into())).map(|s| dates::picture(s, language));
        own.or_else(|| self.pages.date_styles.get(name).cloned()).filter(|p| !p.is_empty()).unwrap_or_else(|| fallback.into())
    }

    pub(super) fn field(&mut self, e: &Element) -> Option<Field> {
        let attr = |name: &str| clip(e.attr(name).unwrap_or_default());
        let fixed = e.attr("text:fixed") == Some("true");
        let format = e.attr("style:num-format").map(|f| super::lists::number_format(Some(f)));
        let kind = match e.name.as_str() {
            _ if e.attr("rt:code").is_some() => FieldKind::Custom { code: e.attr("rt:code")?.into() },
            "text:page-number" => {
                let offset = e.attr("text:page-adjust").and_then(|v| v.parse().ok()).unwrap_or(0);
                FieldKind::PageNumber { format, offset }
            }
            "text:page-count" => FieldKind::PageCount,
            "text:date" => FieldKind::Date { format: self.picture(e, "dd/MM/yyyy"), fixed },
            "text:time" => FieldKind::Time { format: self.picture(e, "HH:mm"), fixed },
            "text:author-name" | "text:initial-creator" => FieldKind::Author,
            "text:title" => FieldKind::Title,
            "text:subject" => FieldKind::Subject,
            "text:file-name" => FieldKind::FileName { with_path: matches!(e.attr("text:display"), Some("full" | "path")) },
            "text:chapter" => FieldKind::Chapter { level: e.attr("text:outline-level").and_then(|v| v.parse().ok()).unwrap_or(1) },
            "text:bookmark-ref" | "text:reference-ref" | "text:sequence-ref" => {
                FieldKind::Reference { bookmark: attr("text:ref-name"), page: e.attr("text:reference-format") == Some("page") }
            }
            "text:sequence" => FieldKind::Sequence { name: attr("text:name"), format: format.unwrap_or(NumberFormat::Decimal) },
            name if CUSTOM.contains(&name) => {
                let mut shell = e.clone();
                shell.children.retain(|n| matches!(n, Node::Element(_)));
                // The value of a user field is declared apart: it travels with the field.
                if name.starts_with("text:user-field") {
                    let declared = shell.attr("text:name").and_then(|n| self.user_fields.get(n));
                    for (key, value) in declared.into_iter().flatten() {
                        shell.set(&format!("rt:{}", key.replace(':', ".")), value.clone())
                    }
                }
                FieldKind::Custom { code: shell.to_xml() }
            }
            _ => return None,
        };
        let result = self.shown(e);
        Some(Field { kind, result })
    }

    /// The text LibreOffice shows for a field, which is not always the one stored in it.
    fn shown(&mut self, e: &Element) -> String {
        let stored = || e.text();
        let name = || e.attr("text:name").unwrap_or_default();
        if e.attr("text:display") == Some("none") && e.name != "text:variable-set" {
            return String::new();
        }
        match e.name.as_str() {
            "text:user-field-get" => self.user_fields.get(name()).and_then(|d| value_of(d)).unwrap_or_else(stored),
            "text:variable-set" | "text:variable-input" => {
                let value = value_of(&e.attrs).unwrap_or_else(stored);
                if self.variables.len() < super::MAX_PENDING {
                    self.variables.insert(name().to_owned(), value);
                }
                if e.attr("text:display") == Some("none") { String::new() } else { stored() }
            }
            "text:variable-get" => self.variables.get(name()).cloned().unwrap_or_else(stored),
            // What is not fixed comes from the data of whoever opens the file, which we do not have.
            n if (n.starts_with("text:sender-") || n == "text:author-initials") && e.attr("text:fixed") == Some("false") => String::new(),
            _ => stored(),
        }
    }

    /// Keeps an element as it is, with the automatic styles and the files it refers to.
    pub(super) fn unknown(&mut self, e: &Element) -> Inline {
        let fallback = e.text();
        let xml = self.portable(e.clone());
        Inline::Unknown { format: "odf".into(), xml: format!("<rt:unknown>{xml}</rt:unknown>"), fallback }
    }

    /// An element as text, preceded by the automatic styles it needs.
    pub(super) fn portable(&mut self, mut element: Element) -> String {
        let mut styles = Vec::new();
        self.gather(&mut element, &mut styles);
        let mut out = String::new();
        if !styles.is_empty() {
            let mut list = Element::new("rt:styles");
            styles.into_iter().for_each(|s| list.push(s));
            list.write(&mut out);
        }
        element.write(&mut out);
        out
    }

    /// Automatic styles get a name made of their content, so that writing them again changes nothing.
    fn gather(&mut self, e: &mut Element, styles: &mut Vec<Element>) {
        for (key, value) in &mut e.attrs {
            let family = match key.as_str() {
                "draw:style-name" => "graphic",
                "draw:text-style-name" => "paragraph",
                "table:style-name" => "table",
                "text:style-name" if e.name == "text:p" || e.name == "text:h" => "paragraph",
                "text:style-name" if e.name == "text:section" || e.name.ends_with("-index") => "section",
                "text:style-name" if e.name == "text:table-of-content" || e.name == "text:bibliography" => "section",
                "text:style-name" => "text",
                _ => continue,
            };
            let Some(style) = self.auto.get(&(family.to_owned(), value.clone())) else { continue };
            let mut style = style.clone();
            style.attrs.retain(|(k, _)| k != "style:name");
            let name = format!("roU{:016x}", hash(&style.to_xml()));
            style.set("style:name", name.clone());
            *value = name;
            if !styles.contains(&style) {
                styles.push(style)
            }
        }
        if let Some(path) = e.attr("xlink:href") {
            self.keep_files(path.trim_start_matches("./"));
        }
        // LibreOffice writes a count of zero, which the schema refuses; it means one column.
        if e.attr("fo:column-count") == Some("0") {
            e.set("fo:column-count", "1")
        }
        for node in &mut e.children {
            if let Node::Element(child) = node {
                self.gather(child, styles)
            }
        }
    }

    /// Copies a member, or a whole sub-document, into the media of the document.
    fn keep_files(&mut self, path: &str) {
        let folder = format!("{path}/");
        for (name, bytes) in &self.files.files {
            if !path.is_empty() && (name == path || name.starts_with(&folder)) {
                super::drawing::add_media(&mut self.doc.media, name, bytes);
            }
        }
    }
}

/// The value written in the attributes of a declaration or of a field.
fn value_of(attributes: &[(String, String)]) -> Option<String> {
    let named = |name: &str| attributes.iter().find(|a| a.0 == name).map(|a| a.1.chars().take(10_000).collect());
    named("office:string-value").or_else(|| named("office:value")).or_else(|| named("office:boolean-value"))
}

/// FNV-1a.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}
