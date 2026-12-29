use crate::{Alignment, CharProps, LineSpacing, ListRef, ParaProps, TableProps, Underline, UnderlineStyle};
use rt_core::{Color, Length};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Stable internal name, such as `Heading1`. The name shown to the user is [`Style::name`].
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct StyleId(pub String);

impl StyleId {
    pub fn normal() -> Self {
        Self("Normal".into())
    }
    pub fn heading(level: u8) -> Self {
        Self(format!("Heading{level}"))
    }
}

impl From<&str> for StyleId {
    fn from(name: &str) -> Self {
        Self(name.to_owned())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum StyleKind {
    Paragraph,
    Character,
    Table,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Style {
    pub name: String,
    pub kind: StyleKind,
    pub based_on: Option<StyleId>,
    /// Style of the paragraph created by Enter at the end of this one.
    pub next: Option<StyleId>,
    pub para: ParaProps,
    pub char: CharProps,
    pub list: Option<ListRef>,
    pub table: Option<TableProps>,
    pub built_in: bool,
    pub hidden: bool,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct StyleSheet {
    pub default_para: ParaProps,
    pub default_char: CharProps,
    pub styles: BTreeMap<StyleId, Style>,
}

impl Style {
    pub fn new(name: &str, kind: StyleKind) -> Self {
        Self {
            name: name.into(),
            kind,
            based_on: None,
            next: None,
            para: ParaProps::default(),
            char: CharProps::default(),
            list: None,
            table: None,
            built_in: false,
            hidden: false,
        }
    }
}

impl StyleSheet {
    /// `id` then its ancestors, nearest first. A loop in a damaged file stops the walk.
    pub fn chain<'a>(&'a self, id: &StyleId) -> Vec<&'a Style> {
        let mut seen: Vec<&StyleId> = Vec::new();
        let mut out = Vec::new();
        let mut next = self.styles.get_key_value(id);
        while let Some((id, style)) = next {
            if seen.contains(&id) {
                break;
            }
            seen.push(id);
            out.push(style);
            next = style.based_on.as_ref().and_then(|id| self.styles.get_key_value(id));
        }
        out
    }

    pub fn built_in() -> Self {
        let mut sheet = Self {
            default_char: CharProps {
                font: Some("Carlito".into()),
                size: Some(Length::pt(11.0)),
                kerning: Some(true),
                ..CharProps::default()
            },
            default_para: ParaProps {
                space_after: Some(Length::pt(8.0)),
                line_spacing: Some(LineSpacing::Proportional(1.08)),
                orphans: Some(2),
                widows: Some(2),
                ..ParaProps::default()
            },
            styles: BTreeMap::new(),
        };
        let normal = Some(StyleId::normal());
        let mut add = |id: &str, name: &str, kind, para: ParaProps, char: CharProps| {
            let root = id == "Normal" || kind == StyleKind::Character;
            let next = if kind == StyleKind::Paragraph && (id.starts_with("Heading") || id == "Title" || id == "Subtitle") {
                normal.clone()
            } else {
                None
            };
            sheet.styles.insert(
                id.into(),
                Style { based_on: if root { None } else { normal.clone() }, next, para, char, built_in: true, ..Style::new(name, kind) },
            );
        };
        let accent = Color::rgb(0x1f, 0x4e, 0x79);
        let colored =
            |size: f64, color: Color| CharProps { size: Some(Length::pt(size)), color: Some(Some(color)), ..CharProps::default() };
        add("Normal", "Normal", StyleKind::Paragraph, ParaProps::default(), CharProps::default());
        for (level, size) in [(1, 20.0), (2, 16.0), (3, 14.0), (4, 12.0), (5, 11.0), (6, 11.0), (7, 11.0), (8, 10.5), (9, 10.5)] {
            let para = ParaProps {
                keep_with_next: Some(true),
                keep_together: Some(true),
                space_before: Some(Length::pt(if level == 1 { 18.0 } else { 10.0 })),
                space_after: Some(Length::pt(4.0)),
                outline_level: Some(level),
                ..ParaProps::default()
            };
            let char = CharProps { bold: Some(level <= 4), italic: Some(matches!(level, 4 | 6 | 8)), ..colored(size, accent) };
            add(&format!("Heading{level}"), &format!("Heading {level}"), StyleKind::Paragraph, para, char);
        }
        add(
            "Title",
            "Title",
            StyleKind::Paragraph,
            ParaProps { space_after: Some(Length::pt(4.0)), contextual_spacing: Some(true), ..ParaProps::default() },
            colored(28.0, Color::BLACK),
        );
        add("Subtitle", "Subtitle", StyleKind::Paragraph, ParaProps::default(), colored(14.0, Color::rgb(0x59, 0x59, 0x59)));
        add(
            "Quote",
            "Quote",
            StyleKind::Paragraph,
            ParaProps {
                alignment: Some(Alignment::Center),
                indent_start: Some(Length::cm(1.5)),
                indent_end: Some(Length::cm(1.5)),
                ..ParaProps::default()
            },
            CharProps { italic: Some(true), ..CharProps::default() },
        );
        add(
            "ListParagraph",
            "List Paragraph",
            StyleKind::Paragraph,
            ParaProps { indent_start: Some(Length::cm(1.27)), contextual_spacing: Some(true), ..ParaProps::default() },
            CharProps::default(),
        );
        add("Caption", "Caption", StyleKind::Paragraph, ParaProps::default(), CharProps { italic: Some(true), ..colored(9.0, accent) });
        add(
            "Header",
            "Header",
            StyleKind::Paragraph,
            ParaProps { space_after: Some(Length::ZERO), ..ParaProps::default() },
            CharProps::default(),
        );
        add(
            "Footer",
            "Footer",
            StyleKind::Paragraph,
            ParaProps { space_after: Some(Length::ZERO), ..ParaProps::default() },
            CharProps::default(),
        );
        add(
            "FootnoteText",
            "Footnote Text",
            StyleKind::Paragraph,
            ParaProps { space_after: Some(Length::ZERO), line_spacing: Some(LineSpacing::Proportional(1.0)), ..ParaProps::default() },
            CharProps { size: Some(Length::pt(10.0)), ..CharProps::default() },
        );
        add(
            "Code",
            "Code",
            StyleKind::Paragraph,
            ParaProps { space_after: Some(Length::ZERO), ..ParaProps::default() },
            CharProps { font: Some("Liberation Mono".into()), size: Some(Length::pt(10.0)), ..CharProps::default() },
        );
        add(
            "FootnoteReference",
            "Footnote Reference",
            StyleKind::Character,
            ParaProps::default(),
            CharProps { position: Some(crate::VerticalPosition::Superscript), ..CharProps::default() },
        );
        add("Strong", "Strong", StyleKind::Character, ParaProps::default(), CharProps { bold: Some(true), ..CharProps::default() });
        add("Emphasis", "Emphasis", StyleKind::Character, ParaProps::default(), CharProps { italic: Some(true), ..CharProps::default() });
        let link = Color::rgb(0x05, 0x63, 0xc1);
        add(
            "Hyperlink",
            "Hyperlink",
            StyleKind::Character,
            ParaProps::default(),
            CharProps {
                color: Some(Some(link)),
                underline: Some(Underline { style: UnderlineStyle::Single, color: None, words_only: false }),
                ..CharProps::default()
            },
        );
        sheet
    }
}
