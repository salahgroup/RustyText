//! Control words that set the format of characters and paragraphs.

use super::header::Header;
use rt_core::{Color, Language, Length};
use rt_document::{
    Alignment, Border, BorderStyle, Borders, CharProps, LineSpacing, ParaProps, Shading, TabAlign, TabLeader, TabStop, Underline,
    UnderlineStyle, VerticalPosition,
};

/// Character state, inherited by groups and reset by `\plain`.
#[derive(Clone, Default, Debug)]
pub(super) struct Chr {
    pub props: CharProps,
    pub font: Option<i32>,
    pub style: Option<i32>,
    pub deleted: bool,
    pub inserted: bool,
    pub author: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Side {
    Top,
    Bottom,
    Start,
    End,
}

/// What `\brdrs` and the like describe.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(super) enum Edge {
    #[default]
    None,
    Paragraph(Side),
    /// All four sides, after `\box`.
    Box,
    Cell(Side),
}

/// Paragraph state, reset by `\pard`.
#[derive(Clone, Default, Debug)]
pub(super) struct Par {
    pub props: ParaProps,
    pub style: i32,
    pub list: Option<i32>,
    pub level: u8,
    pub in_table: bool,
    pub depth: u32,
    tab_align: Option<TabAlign>,
    tab_leader: Option<TabLeader>,
    pub edge: Edge,
}

/// A length in twips, kept in a sensible range.
pub(super) fn twips(n: i32) -> Length {
    Length::twips(i64::from(n.clamp(-200_000, 200_000)))
}

fn underline(style: UnderlineStyle, words_only: bool) -> Option<Underline> {
    Some(Underline { style, color: None, words_only })
}

/// Applies a character control word; false when the word is not one.
pub(super) fn char_word(chr: &mut Chr, header: &Header, word: &str, number: Option<i32>) -> bool {
    let on = number != Some(0);
    let n = number.unwrap_or(0);
    let p = &mut chr.props;
    match word {
        "plain" => *chr = Chr::default(),
        "b" => p.bold = Some(on),
        "i" => p.italic = Some(on),
        "strike" => p.strike = Some(on),
        "striked" => p.double_strike = Some(on),
        "scaps" => p.small_caps = Some(on),
        "caps" => p.all_caps = Some(on),
        "v" => p.hidden = Some(on),
        "outl" => p.outline = Some(on),
        "shad" => p.shadow = Some(on),
        "f" => {
            chr.font = Some(n);
            p.font = header.font_name(n);
        }
        "fs" => p.size = Some(Length(Length::PER_POINT / 2 * i64::from(n.clamp(1, 3_276)))),
        "cf" => p.color = Some(header.color(n)),
        "cb" | "highlight" | "chcbpat" => p.highlight = Some(header.color(n)),
        "super" => p.position = Some(VerticalPosition::Superscript),
        "sub" => p.position = Some(VerticalPosition::Subscript),
        "nosupersub" => p.position = None,
        "up" | "dn" => {
            let size = p.size.map_or(12.0, Length::to_pt).max(1.0);
            let raise = f64::from(n.clamp(-2_000, 2_000)) / 2.0 / size * if word == "up" { 1.0 } else { -1.0 };
            p.position = (raise != 0.0).then_some(VerticalPosition::Custom { raise, scale: 1.0 });
        }
        "expndtw" => p.spacing = Some(twips(n)),
        "charscalex" => p.scale = Some(f64::from(n.clamp(1, 600)) / 100.0),
        "kerning" => p.kerning = Some(n > 0),
        "lang" => p.language = language_tag(n).map(|t| Language(t.into())),
        "cs" => chr.style = Some(n),
        "deleted" => chr.deleted = on,
        "revised" => chr.inserted = on,
        "revauth" | "revauthdel" => chr.author = n,
        "ulc" => {
            if let Some(u) = p.underline.as_mut() {
                u.color = header.color(n)
            }
        }
        _ => {
            let style = match word {
                "ul" => UnderlineStyle::Single,
                "ulnone" => UnderlineStyle::None,
                "uld" => UnderlineStyle::Dotted,
                "uldb" => UnderlineStyle::Double,
                "ulth" => UnderlineStyle::Thick,
                "uldash" => UnderlineStyle::Dashed,
                "ulldash" => UnderlineStyle::LongDash,
                "uldashd" => UnderlineStyle::DotDash,
                "uldashdd" => UnderlineStyle::DotDotDash,
                "ulwave" => UnderlineStyle::Wave,
                "ulw" => UnderlineStyle::Single,
                _ => return false,
            };
            p.underline = underline(if on { style } else { UnderlineStyle::None }, word == "ulw");
        }
    }
    true
}

fn side(borders: &mut Borders, side: Side) -> &mut Option<Border> {
    match side {
        Side::Top => &mut borders.top,
        Side::Bottom => &mut borders.bottom,
        Side::Start => &mut borders.start,
        Side::End => &mut borders.end,
    }
}

/// Applies a word that describes the line of a border; false when the word is not one.
pub(super) fn border_word(line: &mut Option<Border>, header: &Header, word: &str, n: i32) -> bool {
    let empty = Border { style: BorderStyle::Single, width: Length::twips(15), color: None, padding: Length::ZERO };
    let style = match word {
        "brdrs" | "brdrhair" => Some(BorderStyle::Single),
        "brdrdb" => Some(BorderStyle::Double),
        "brdrth" => Some(BorderStyle::Thick),
        "brdrdot" => Some(BorderStyle::Dotted),
        "brdrdash" | "brdrdashsm" => Some(BorderStyle::Dashed),
        "brdrdashd" => Some(BorderStyle::DotDash),
        "brdrdashdd" => Some(BorderStyle::DotDotDash),
        "brdrtriple" => Some(BorderStyle::Triple),
        "brdrwavy" => Some(BorderStyle::Wave),
        "brdrinset" => Some(BorderStyle::Inset),
        "brdroutset" => Some(BorderStyle::Outset),
        "brdremboss" => Some(BorderStyle::Ridge),
        "brdrengrave" => Some(BorderStyle::Groove),
        "brdrnil" | "brdrnone" => {
            *line = None;
            return true;
        }
        "brdrw" | "brsp" | "brdrcf" => None,
        _ => return false,
    };
    let border = line.get_or_insert(empty);
    match word {
        "brdrw" => border.width = twips(n.clamp(0, 1_440)),
        "brsp" => border.padding = twips(n.clamp(0, 31_680)),
        "brdrcf" => border.color = header.color(n),
        _ => border.style = style.unwrap_or(border.style),
    }
    true
}

fn percent(n: i32) -> u8 {
    (n.clamp(0, 10_000) / 100) as u8
}

/// Applies a paragraph control word; false when the word is not one.
pub(super) fn para_word(par: &mut Par, header: &Header, word: &str, number: Option<i32>) -> bool {
    let on = number != Some(0);
    let n = number.unwrap_or(0);
    let p = &mut par.props;
    match word {
        "pard" => *par = Par::default(),
        "s" => par.style = n,
        "ls" => par.list = (n > 0).then_some(n),
        "ilvl" => par.level = n.clamp(0, 8) as u8,
        "intbl" => par.in_table = true,
        "itap" => par.depth = n.clamp(0, 100) as u32,
        "ql" => p.alignment = Some(Alignment::Start),
        "qr" => p.alignment = Some(Alignment::End),
        "qc" => p.alignment = Some(Alignment::Center),
        "qj" => p.alignment = Some(Alignment::Justify),
        "qd" => p.alignment = Some(Alignment::Distribute),
        "li" | "lin" => p.indent_start = Some(twips(n)),
        "ri" | "rin" => p.indent_end = Some(twips(n)),
        "fi" => p.indent_first = Some(twips(n)),
        "sb" => p.space_before = Some(twips(n)),
        "sa" => p.space_after = Some(twips(n)),
        "sl" => {
            p.line_spacing = match n {
                0 => None,
                n if n < 0 => Some(LineSpacing::Exact(twips(n.saturating_neg()))),
                n => Some(LineSpacing::AtLeast(twips(n))),
            }
        }
        "slmult" if n == 1 => {
            if let Some(LineSpacing::AtLeast(l)) = p.line_spacing {
                p.line_spacing = Some(LineSpacing::Proportional((l.to_twips() as f64 / 240.0 * 100.0).round() / 100.0));
            }
        }
        "keep" => p.keep_together = Some(true),
        "keepn" => p.keep_with_next = Some(true),
        "pagebb" => p.page_break_before = Some(true),
        "widctlpar" => (p.orphans, p.widows) = (Some(2), Some(2)),
        "nowidctlpar" => (p.orphans, p.widows) = (Some(0), Some(0)),
        "hyphpar" => p.hyphenate = Some(on),
        "rtlpar" => p.right_to_left = Some(true),
        "ltrpar" => p.right_to_left = None,
        "contextualspace" => p.contextual_spacing = Some(true),
        "outlinelevel" => p.outline_level = Some(if (0..9).contains(&n) { n as u8 + 1 } else { 0 }),
        "cbpat" => p.shading.get_or_insert_with(Shading::default).fill = header.color(n),
        "cfpat" => p.shading.get_or_insert_with(Shading::default).foreground = header.color(n),
        "shading" => p.shading.get_or_insert_with(Shading::default).pattern = percent(n),
        "brdrt" => par.edge = Edge::Paragraph(Side::Top),
        "brdrb" => par.edge = Edge::Paragraph(Side::Bottom),
        "brdrl" => par.edge = Edge::Paragraph(Side::Start),
        "brdrr" => par.edge = Edge::Paragraph(Side::End),
        "box" => par.edge = Edge::Box,
        "tqr" => par.tab_align = Some(TabAlign::End),
        "tqc" => par.tab_align = Some(TabAlign::Center),
        "tqdec" => par.tab_align = Some(TabAlign::Decimal),
        "tldot" => par.tab_leader = Some(TabLeader::Dots),
        "tlhyph" => par.tab_leader = Some(TabLeader::Dashes),
        "tlul" | "tlth" => par.tab_leader = Some(TabLeader::Line),
        "tlmdot" => par.tab_leader = Some(TabLeader::MiddleDots),
        "tx" | "tb" => {
            let align = if word == "tb" { TabAlign::Bar } else { par.tab_align.take().unwrap_or(TabAlign::Start) };
            let tab = TabStop { position: twips(n), align, leader: par.tab_leader.take().unwrap_or(TabLeader::None) };
            let tabs = p.tabs.get_or_insert_with(Vec::new);
            if tabs.len() < 100 {
                tabs.push(tab);
            }
        }
        _ => return paragraph_border(par, header, word, n),
    }
    true
}

fn paragraph_border(par: &mut Par, header: &Header, word: &str, n: i32) -> bool {
    let mut borders = par.props.borders.unwrap_or_default();
    let known = match par.edge {
        Edge::Paragraph(at) => border_word(side(&mut borders, at), header, word, n),
        Edge::Box => {
            let mut line = borders.top;
            let known = border_word(&mut line, header, word, n);
            if known {
                (borders.top, borders.bottom, borders.start, borders.end) = (line, line, line, line);
            }
            known
        }
        _ => false,
    };
    if known {
        par.props.borders = (borders != Borders::default()).then_some(borders);
    }
    known
}

/// Border of a cell, chosen by `\clbrdr*`.
pub(super) fn cell_side(borders: &mut Borders, at: Side) -> &mut Option<Border> {
    side(borders, at)
}

/// Windows language numbers of the common languages.
const LANGUAGES: [(i32, &str); 24] = [
    (1025, "ar-SA"),
    (1028, "zh-TW"),
    (1031, "de-DE"),
    (1032, "el-GR"),
    (1033, "en-US"),
    (1036, "fr-FR"),
    (1037, "he-IL"),
    (1040, "it-IT"),
    (1041, "ja-JP"),
    (1042, "ko-KR"),
    (1043, "nl-NL"),
    (1045, "pl-PL"),
    (1046, "pt-BR"),
    (1049, "ru-RU"),
    (1053, "sv-SE"),
    (1055, "tr-TR"),
    (2052, "zh-CN"),
    (2055, "de-CH"),
    (2057, "en-GB"),
    (2060, "fr-BE"),
    (2070, "pt-PT"),
    (3082, "es-ES"),
    (3084, "fr-CA"),
    (4108, "fr-CH"),
];

pub(super) fn language_tag(number: i32) -> Option<&'static str> {
    LANGUAGES.iter().find(|l| l.0 == number).map(|l| l.1)
}

pub(super) fn language_number(tag: &str) -> Option<i32> {
    LANGUAGES.iter().find(|l| l.1.eq_ignore_ascii_case(tag)).map(|l| l.0)
}

/// Colour `n` of the table, where the empty first entry means "automatic".
pub(super) fn table_color(colors: &[Option<Color>], n: i32) -> Option<Color> {
    usize::try_from(n).ok().and_then(|n| colors.get(n).copied().flatten())
}
