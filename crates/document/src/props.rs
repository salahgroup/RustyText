use rt_core::{Color, Language, Length};
use serde::{Deserialize, Serialize};

/// Character formatting. `None` means "inherited".
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct CharProps {
    pub font: Option<String>,
    /// Fonts for East Asian and complex scripts, when they differ.
    pub font_asian: Option<String>,
    pub font_complex: Option<String>,
    pub size: Option<Length>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<Underline>,
    pub strike: Option<bool>,
    pub double_strike: Option<bool>,
    /// `Some(None)` is the automatic colour: black, or white on a dark background.
    pub color: Option<Option<Color>>,
    pub highlight: Option<Option<Color>>,
    pub position: Option<VerticalPosition>,
    pub small_caps: Option<bool>,
    pub all_caps: Option<bool>,
    pub hidden: Option<bool>,
    pub outline: Option<bool>,
    pub shadow: Option<bool>,
    /// Space added after each character.
    pub spacing: Option<Length>,
    /// Horizontal scale, 1.0 being normal.
    pub scale: Option<f64>,
    pub kerning: Option<bool>,
    pub language: Option<Language>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Underline {
    pub style: UnderlineStyle,
    pub color: Option<Color>,
    pub words_only: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum UnderlineStyle {
    None,
    Single,
    Double,
    Thick,
    Dotted,
    Dashed,
    LongDash,
    DotDash,
    DotDotDash,
    Wave,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum VerticalPosition {
    Baseline,
    Superscript,
    Subscript,
    /// `raise` is a share of the font size, positive upwards; `scale` the relative size.
    Custom {
        raise: f64,
        scale: f64,
    },
}

/// Paragraph formatting. `None` means "inherited".
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ParaProps {
    pub alignment: Option<Alignment>,
    pub indent_start: Option<Length>,
    pub indent_end: Option<Length>,
    /// Negative for a hanging indent.
    pub indent_first: Option<Length>,
    pub space_before: Option<Length>,
    pub space_after: Option<Length>,
    /// No space between two paragraphs of the same style.
    pub contextual_spacing: Option<bool>,
    pub line_spacing: Option<LineSpacing>,
    pub tabs: Option<Vec<TabStop>>,
    pub keep_with_next: Option<bool>,
    pub keep_together: Option<bool>,
    pub page_break_before: Option<bool>,
    /// Lines kept at the bottom and top of a page; 0 turns the control off.
    pub orphans: Option<u8>,
    pub widows: Option<u8>,
    pub hyphenate: Option<bool>,
    pub right_to_left: Option<bool>,
    pub borders: Option<Borders>,
    pub shading: Option<Shading>,
    /// 1 to 9 for headings, 0 for body text.
    pub outline_level: Option<u8>,
    pub drop_cap: Option<DropCap>,
}

/// Raised initial: `lines` high, over `chars` characters.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DropCap {
    pub lines: u8,
    pub chars: u8,
    pub distance: Length,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Alignment {
    Start,
    Center,
    End,
    Justify,
    Distribute,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum LineSpacing {
    /// Multiple of the natural height of the line.
    Proportional(f64),
    AtLeast(Length),
    Exact(Length),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TabStop {
    pub position: Length,
    pub align: TabAlign,
    pub leader: TabLeader,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TabAlign {
    Start,
    Center,
    End,
    Decimal,
    Bar,
    /** Removes an inherited stop. */
    Clear,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TabLeader {
    None,
    Dots,
    Dashes,
    Line,
    MiddleDots,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Borders {
    pub top: Option<Border>,
    pub end: Option<Border>,
    pub bottom: Option<Border>,
    pub start: Option<Border>,
    /// Between two paragraphs with the same borders, or between inner rows and columns of a table.
    pub inside_horizontal: Option<Border>,
    pub inside_vertical: Option<Border>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Border {
    pub style: BorderStyle,
    pub width: Length,
    pub color: Option<Color>,
    /** Gap between line and text. */
    pub padding: Length,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum BorderStyle {
    None,
    Single,
    Double,
    Thick,
    Dotted,
    Dashed,
    DotDash,
    DotDotDash,
    Triple,
    Wave,
    Inset,
    Outset,
    Groove,
    Ridge,
}

/// Background; `pattern` is the share of `foreground` laid over `fill`, from 0 to 100.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Shading {
    pub fill: Option<Color>,
    pub foreground: Option<Color>,
    pub pattern: u8,
}

macro_rules! overlay {
    ($type:ident { $($field:ident),* $(,)? }) => {
        impl $type {
            /// Takes every value that `over` sets.
            pub fn apply(&mut self, over: &Self) { $(if over.$field.is_some() { self.$field.clone_from(&over.$field) })* }
            /// True when nothing is set.
            pub fn is_empty(&self) -> bool { true $(&& self.$field.is_none())* }
            /// Keeps only the values that are the same in both: the state of a selection with mixed formats.
            pub fn common(&self, other: &Self) -> Self { Self { $($field: if self.$field == other.$field { self.$field.clone() } else { None }),* } }
        }
    };
}

overlay!(CharProps {
    font,
    font_asian,
    font_complex,
    size,
    bold,
    italic,
    underline,
    strike,
    double_strike,
    color,
    highlight,
    position,
    small_caps,
    all_caps,
    hidden,
    outline,
    shadow,
    spacing,
    scale,
    kerning,
    language,
});
overlay!(ParaProps {
    alignment,
    indent_start,
    indent_end,
    indent_first,
    space_before,
    space_after,
    contextual_spacing,
    line_spacing,
    tabs,
    keep_with_next,
    keep_together,
    page_break_before,
    orphans,
    widows,
    hyphenate,
    right_to_left,
    borders,
    shading,
    outline_level,
    drop_cap,
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_keeps_what_is_not_set() {
        let mut base = CharProps { bold: Some(true), size: Some(Length::pt(12.0)), ..CharProps::default() };
        base.apply(&CharProps { bold: Some(false), ..CharProps::default() });
        assert_eq!((base.bold, base.size), (Some(false), Some(Length::pt(12.0))));
        assert_eq!(base.common(&CharProps { bold: Some(false), ..CharProps::default() }).size, None);
    }
}
