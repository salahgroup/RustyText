//! Fields.

use super::Writer;
use super::lists::num_format;
use crate::common::dates;
use crate::common::xml::{Element, parse_fragment};
use rt_document::{Field, FieldKind};

impl Writer<'_> {
    fn date_style(&mut self, tag: &str, picture: &str) -> String {
        let mut style = Element::new(tag);
        dates::elements(picture).into_iter().for_each(|e| style.push(e));
        // Without a language the names and order would be those of the reader's system.
        if let Some(language) = &self.doc.styles.default_char.language {
            let mut parts = language.0.split('-');
            style.set("number:language", parts.next().unwrap_or_default());
            if let Some(country) = parts.next_back() {
                style.set("number:country", country)
            }
        }
        self.auto.intern("N", style)
    }

    /// LibreOffice drops the variables that are not declared.
    fn declare_variable(&mut self, field: &Element) {
        if matches!(field.name.as_str(), "text:variable-set" | "text:variable-get" | "text:variable-input")
            && let Some(name) = field.attr("text:name")
        {
            let kind = field.attr("office:value-type").unwrap_or("string");
            let declaration = Element::new("text:variable-decl").with("office:value-type", kind).with("text:name", name);
            let known = self.variables.entry(name.to_owned()).or_insert_with(|| declaration.clone());
            if field.attr("office:value-type").is_some() {
                *known = declaration
            }
        }
    }

    /// Moves the value a user field carries to the declarations.
    fn declare_user_field(&mut self, field: &mut Element) {
        let mut declaration = Element::new("text:user-field-decl");
        field.attrs.retain(|(key, value)| match key.strip_prefix("rt:office.") {
            Some(name) => {
                declaration.set(&format!("office:{name}"), value.clone());
                false
            }
            None => true,
        });
        if let Some(name) = field.attr("text:name")
            && !declaration.attrs.is_empty()
        {
            self.user_fields.insert(name.to_owned(), declaration.with("text:name", name));
        }
    }

    pub(super) fn field(&mut self, field: &Field) -> Element {
        // The model keeps no value for a fixed date, and LibreOffice would show today's: the text goes as it is.
        let fixed = match &field.kind {
            FieldKind::Date { format, fixed: true } => Some(("rt:date", format)),
            FieldKind::Time { format, fixed: true } => Some(("rt:time", format)),
            _ => None,
        };
        if let Some((attr, format)) = fixed.filter(|_| !field.result.is_empty()) {
            let mut e = Element::new("text:span").with(attr, format.clone());
            e.text_node(&field.result);
            return e;
        }
        let mut e = match &field.kind {
            FieldKind::PageNumber { format, offset } => {
                let adjust = (*offset != 0).then(|| offset.to_string());
                Element::new("text:page-number")
                    .with("text:select-page", "current")
                    .opt("style:num-format", format.map(num_format))
                    .opt("text:page-adjust", adjust)
            }
            FieldKind::PageCount => Element::new("text:page-count"),
            FieldKind::Date { format, fixed } => Element::new("text:date")
                .with("style:data-style-name", self.date_style("number:date-style", format))
                .with("text:fixed", fixed.to_string()),
            FieldKind::Time { format, fixed } => Element::new("text:time")
                .with("style:data-style-name", self.date_style("number:time-style", format))
                .with("text:fixed", fixed.to_string()),
            FieldKind::Author => Element::new("text:author-name"),
            FieldKind::Title => Element::new("text:title"),
            FieldKind::Subject => Element::new("text:subject"),
            FieldKind::FileName { with_path } => {
                Element::new("text:file-name").with("text:display", if *with_path { "full" } else { "name-and-extension" })
            }
            FieldKind::Chapter { level } => {
                Element::new("text:chapter").with("text:display", "name").with("text:outline-level", level.to_string())
            }
            FieldKind::Reference { bookmark, page } => Element::new("text:bookmark-ref")
                .with("text:reference-format", if *page { "page" } else { "text" })
                .with("text:ref-name", bookmark.clone()),
            FieldKind::Sequence { name, format } => {
                self.sequences.insert(name.clone());
                Element::new("text:sequence")
                    .with("text:name", name.clone())
                    .with("text:formula", format!("ooow:{name}+1"))
                    .with("style:num-format", num_format(*format))
            }
            FieldKind::Custom { code } => {
                let own = code.starts_with('<').then(|| parse_fragment(code).ok()).flatten();
                let own = own.and_then(|f| f.elements().next().cloned()).filter(|e| e.name.starts_with("text:"));
                match own {
                    Some(mut e) => {
                        self.declare_user_field(&mut e);
                        self.declare_variable(&e);
                        e
                    }
                    None => Element::new("text:text-input").with("rt:code", code.clone()),
                }
            }
        };
        if !field.result.is_empty() {
            e.text_node(&field.result)
        }
        e
    }
}
