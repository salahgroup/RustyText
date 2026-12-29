//! Correspondence between OOXML attribute values and model variants, used in both directions.

use rt_core::Color;
use rt_document::{
    BorderStyle, CellVertical, HorizontalAlign, HorizontalFrom, NumberFormat, SectionStart, TabAlign, TabLeader, UnderlineStyle,
    VerticalAlign, VerticalFrom,
};

/// Variant of an OOXML name; the first entry of a variant is the one written.
pub(crate) fn variant<T: Clone>(table: &[(&str, T)], name: &str) -> Option<T> {
    table.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone())
}

/// OOXML name of a variant.
pub(crate) fn name<T: PartialEq>(table: &[(&'static str, T)], value: &T) -> Option<&'static str> {
    table.iter().find(|(_, v)| v == value).map(|(n, _)| *n)
}

pub(crate) const UNDERLINES: &[(&str, UnderlineStyle)] = &[
    ("none", UnderlineStyle::None),
    ("single", UnderlineStyle::Single),
    ("double", UnderlineStyle::Double),
    ("thick", UnderlineStyle::Thick),
    ("dotted", UnderlineStyle::Dotted),
    ("dash", UnderlineStyle::Dashed),
    ("dashLong", UnderlineStyle::LongDash),
    ("dotDash", UnderlineStyle::DotDash),
    ("dotDotDash", UnderlineStyle::DotDotDash),
    ("wave", UnderlineStyle::Wave),
    ("dottedHeavy", UnderlineStyle::Dotted),
    ("dashedHeavy", UnderlineStyle::Dashed),
    ("dashLongHeavy", UnderlineStyle::LongDash),
    ("dashDotHeavy", UnderlineStyle::DotDash),
    ("dashDotDotHeavy", UnderlineStyle::DotDotDash),
    ("wavyHeavy", UnderlineStyle::Wave),
    ("wavyDouble", UnderlineStyle::Wave),
    ("words", UnderlineStyle::Single),
];

pub(crate) const BORDERS: &[(&str, BorderStyle)] = &[
    ("nil", BorderStyle::None),
    ("none", BorderStyle::None),
    ("single", BorderStyle::Single),
    ("double", BorderStyle::Double),
    ("thick", BorderStyle::Thick),
    ("dotted", BorderStyle::Dotted),
    ("dashed", BorderStyle::Dashed),
    ("dotDash", BorderStyle::DotDash),
    ("dotDotDash", BorderStyle::DotDotDash),
    ("triple", BorderStyle::Triple),
    ("wave", BorderStyle::Wave),
    ("inset", BorderStyle::Inset),
    ("outset", BorderStyle::Outset),
    ("threeDEngrave", BorderStyle::Groove),
    ("threeDEmboss", BorderStyle::Ridge),
    ("dashSmallGap", BorderStyle::Dashed),
];

pub(crate) const TABS: &[(&str, TabAlign)] = &[
    ("left", TabAlign::Start),
    ("start", TabAlign::Start),
    ("num", TabAlign::Start),
    ("center", TabAlign::Center),
    ("right", TabAlign::End),
    ("end", TabAlign::End),
    ("decimal", TabAlign::Decimal),
    ("bar", TabAlign::Bar),
    ("clear", TabAlign::Clear),
];

pub(crate) const LEADERS: &[(&str, TabLeader)] = &[
    ("none", TabLeader::None),
    ("dot", TabLeader::Dots),
    ("hyphen", TabLeader::Dashes),
    ("underscore", TabLeader::Line),
    ("middleDot", TabLeader::MiddleDots),
    ("heavy", TabLeader::Line),
];

pub(crate) const NUMBER_FORMATS: &[(&str, NumberFormat)] = &[
    ("decimal", NumberFormat::Decimal),
    ("decimalZero", NumberFormat::DecimalZero),
    ("upperRoman", NumberFormat::UpperRoman),
    ("lowerRoman", NumberFormat::LowerRoman),
    ("upperLetter", NumberFormat::UpperLetter),
    ("lowerLetter", NumberFormat::LowerLetter),
    ("ordinal", NumberFormat::Ordinal),
    ("none", NumberFormat::None),
];

/// Names used by the `\*` switch of fields.
pub(crate) const FIELD_FORMATS: &[(&str, NumberFormat)] = &[
    ("Arabic", NumberFormat::Decimal),
    ("ROMAN", NumberFormat::UpperRoman),
    ("roman", NumberFormat::LowerRoman),
    ("ALPHABETIC", NumberFormat::UpperLetter),
    ("alphabetic", NumberFormat::LowerLetter),
    ("Ordinal", NumberFormat::Ordinal),
];

pub(crate) const SECTION_STARTS: &[(&str, SectionStart)] = &[
    ("nextPage", SectionStart::NewPage),
    ("evenPage", SectionStart::EvenPage),
    ("oddPage", SectionStart::OddPage),
    ("nextColumn", SectionStart::NewColumn),
    ("continuous", SectionStart::Continuous),
];

pub(crate) const HORIZONTAL_FROM: &[(&str, HorizontalFrom)] = &[
    ("page", HorizontalFrom::Page),
    ("margin", HorizontalFrom::Margin),
    ("column", HorizontalFrom::Column),
    ("character", HorizontalFrom::Character),
];

pub(crate) const VERTICAL_FROM: &[(&str, VerticalFrom)] = &[
    ("page", VerticalFrom::Page),
    ("margin", VerticalFrom::Margin),
    ("paragraph", VerticalFrom::Paragraph),
    ("line", VerticalFrom::Line),
    ("text", VerticalFrom::Paragraph),
];

pub(crate) const HORIZONTAL_ALIGN: &[(&str, HorizontalAlign)] = &[
    ("left", HorizontalAlign::Left),
    ("center", HorizontalAlign::Center),
    ("right", HorizontalAlign::Right),
    ("inside", HorizontalAlign::Inside),
    ("outside", HorizontalAlign::Outside),
];

pub(crate) const VERTICAL_ALIGN: &[(&str, VerticalAlign)] =
    &[("top", VerticalAlign::Top), ("center", VerticalAlign::Center), ("bottom", VerticalAlign::Bottom)];

pub(crate) const CELL_VERTICAL: &[(&str, CellVertical)] =
    &[("top", CellVertical::Top), ("center", CellVertical::Center), ("bottom", CellVertical::Bottom)];

/// The sixteen colours of `w:highlight`.
pub(crate) const HIGHLIGHTS: &[(&str, Color)] = &[
    ("black", Color::rgb(0, 0, 0)),
    ("blue", Color::rgb(0, 0, 255)),
    ("cyan", Color::rgb(0, 255, 255)),
    ("green", Color::rgb(0, 255, 0)),
    ("magenta", Color::rgb(255, 0, 255)),
    ("red", Color::rgb(255, 0, 0)),
    ("yellow", Color::rgb(255, 255, 0)),
    ("white", Color::rgb(255, 255, 255)),
    ("darkBlue", Color::rgb(0, 0, 128)),
    ("darkCyan", Color::rgb(0, 128, 128)),
    ("darkGreen", Color::rgb(0, 128, 0)),
    ("darkMagenta", Color::rgb(128, 0, 128)),
    ("darkRed", Color::rgb(128, 0, 0)),
    ("darkYellow", Color::rgb(128, 128, 0)),
    ("darkGray", Color::rgb(128, 128, 128)),
    ("lightGray", Color::rgb(192, 192, 192)),
];

/// Style names Word writes in lower case, and the internal identifier and name of the model.
pub(crate) const BUILT_IN_STYLES: &[(&str, &str, &str)] = &[
    ("heading 1", "Heading1", "Heading 1"),
    ("heading 2", "Heading2", "Heading 2"),
    ("heading 3", "Heading3", "Heading 3"),
    ("heading 4", "Heading4", "Heading 4"),
    ("heading 5", "Heading5", "Heading 5"),
    ("heading 6", "Heading6", "Heading 6"),
    ("heading 7", "Heading7", "Heading 7"),
    ("heading 8", "Heading8", "Heading 8"),
    ("heading 9", "Heading9", "Heading 9"),
    ("Title", "Title", "Title"),
    ("Subtitle", "Subtitle", "Subtitle"),
    ("Quote", "Quote", "Quote"),
    ("List Paragraph", "ListParagraph", "List Paragraph"),
    ("caption", "Caption", "Caption"),
    ("header", "Header", "Header"),
    ("footer", "Footer", "Footer"),
    ("footnote text", "FootnoteText", "Footnote Text"),
    ("footnote reference", "FootnoteReference", "Footnote Reference"),
    ("Strong", "Strong", "Strong"),
    ("Emphasis", "Emphasis", "Emphasis"),
    ("Hyperlink", "Hyperlink", "Hyperlink"),
];
