use crate::binary::*;
use rt_core::{Color, Length, Result};
use rt_document::*;

pub struct Runs<'a>(Vec<(usize, usize, &'a [u8])>);
impl<'a> Runs<'a> {
    pub fn load(f: &'a File, para: bool) -> Result<Self> {
        let b = f.part(if para { 13 } else { 12 })?;
        let n = plc(b, 4)?;
        let mut runs = Vec::new();
        for i in 0..n {
            let page = (b.long((n + 1 + i) * 4) & 0x3fffff) * 512;
            let g = f.word.part(page, 512)?;
            let count = g.byte(511) as usize;
            let stride = if para { 13 } else { 1 };
            if count * (4 + stride) > 507 {
                return Err(bad());
            }
            for j in 0..count {
                if runs.len() >= 200_000 {
                    return Err(limit());
                }
                let a = g.long(4 * j);
                let end = g.long(4 * j + 4);
                let off = g.byte(4 * (count + 1) + j * stride) as usize * 2;
                let v = if off == 0 {
                    &[][..]
                } else {
                    let size = g.byte(off) as usize;
                    if !para {
                        g.part(off + 1, size)?
                    } else if size == 0 {
                        g.part(off + 2, g.byte(off + 1) as usize * 2)?
                    } else {
                        g.part(off + 1, size * 2 - 1)?
                    }
                };
                runs.push((a, end, v));
            }
        }
        runs.sort_unstable_by_key(|r| r.0);
        Ok(Self(runs))
    }
    pub fn at(&self, fc: usize) -> &'a [u8] {
        let n = self.0.partition_point(|r| r.0 <= fc);
        match self.0.get(n.wrapping_sub(1)) {
            Some((_, end, b)) if fc < *end => b,
            _ => &[],
        }
    }
}

pub fn sprms(mut data: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let op = take(&mut data, 2).ok()?.word(0);
        let len = match op >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            _ if op == 0xd608 => take(&mut data, 2).ok()?.word(0).checked_sub(1)? as usize,
            _ => {
                let n = take(&mut data, 1).ok()?.byte(0) as usize;
                if op == 0xc615 && n == 255 {
                    let i = 1 + 4 * data.byte(0) as usize;
                    i + 1 + 3 * data.byte(i) as usize
                } else {
                    n
                }
            }
        };
        Some((op, take(&mut data, len).ok()?))
    })
}

pub fn tw(b: &[u8]) -> Length {
    Length::twips(b.word(0) as i16 as i64)
}
fn palette(i: u8) -> Option<Color> {
    let c = [
        0, 0x0000ff, 0xffff, 0x00ff00, 0xff00ff, 0xff0000, 0xffff00, 0xffffff, 0x80, 0x8080, 0x8000, 0x800080, 0x800000, 0x808000,
        0x808080, 0xc0c0c0,
    ];
    let v = *c.get(i.checked_sub(1)? as usize)?;
    Some(Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}
pub fn rgb(b: &[u8]) -> Option<Color> {
    (b.len() >= 4 && b.byte(3) == 0).then(|| Color::rgb(b.byte(0), b.byte(1), b.byte(2)))
}
pub fn border(b: &[u8]) -> Option<Border> {
    let (color, v) = if b.len() >= 8 { (rgb(b), b.get(4..)?) } else { (palette(b.byte(2)), b) };
    let style = match v.byte(1) {
        0 | 255 => return None,
        2 => BorderStyle::Thick,
        3 => BorderStyle::Double,
        6 => BorderStyle::Dotted,
        7 => BorderStyle::Dashed,
        8 => BorderStyle::DotDash,
        9 => BorderStyle::DotDotDash,
        10 => BorderStyle::Triple,
        20 | 21 => BorderStyle::Wave,
        _ => BorderStyle::Single,
    };
    Some(Border {
        style,
        color,
        width: Length::pt(f64::from(v.byte(0)) / 8.),
        padding: Length::pt(f64::from(v.byte(if b.len() >= 8 { 2 } else { 3 }) & 31)),
    })
}
pub fn shading(b: &[u8]) -> Shading {
    let (foreground, fill, p) = if b.len() >= 10 {
        (rgb(b), rgb(b.get(4..).unwrap_or_default()), b.word(8))
    } else {
        let v = b.word(0);
        (palette((v & 31) as u8), palette((v >> 5 & 31) as u8), v >> 10)
    };
    let pattern = [0, 100, 5, 10, 20, 25, 30, 40, 50, 60, 70, 75, 80, 90].get(p as usize).copied().unwrap_or_default();
    Shading { foreground, fill, pattern }
}
pub fn side(b: &mut Borders, id: u16, v: Option<Border>) {
    match id {
        0 => b.top = v,
        1 => b.start = v,
        2 => b.bottom = v,
        3 => b.end = v,
        4 => b.inside_horizontal = v,
        _ => b.inside_vertical = v,
    }
}
pub fn alignment(v: u8) -> Alignment {
    match v {
        1 => Alignment::Center,
        2 => Alignment::End,
        3 => Alignment::Justify,
        4 => Alignment::Distribute,
        _ => Alignment::Start,
    }
}
fn tabs(b: &[u8], wide: bool) -> Vec<TabStop> {
    let mut out = vec![];
    let del = b.byte(0) as usize;
    let at = 1 + del * if wide { 4 } else { 2 };
    let add = b.byte(at) as usize;
    if b.len() < at + 1 + 3 * add {
        return out;
    }
    for i in 0..del + add {
        let (pos, v) = if i < del { (1 + 2 * i, 5) } else { (at + 1 + 2 * (i - del), b.byte(at + 1 + 2 * add + i - del)) };
        let align = match v & 7 {
            1 => TabAlign::Center,
            2 => TabAlign::End,
            3 => TabAlign::Decimal,
            4 => TabAlign::Bar,
            5 => TabAlign::Clear,
            _ => TabAlign::Start,
        };
        let leader = match (v >> 3) & 7 {
            1 => TabLeader::Dots,
            2 => TabLeader::Dashes,
            3 | 4 => TabLeader::Line,
            5 => TabLeader::MiddleDots,
            _ => TabLeader::None,
        };
        out.push(TabStop { position: tw(b.get(pos..).unwrap_or_default()), align, leader });
    }
    out
}

#[derive(Default)]
pub struct Pap {
    pub props: ParaProps,
    pub list: Option<ListRef>,
    pub table: bool,
    pub row: bool,
}
impl Pap {
    pub fn apply(&mut self, op: u16, b: &[u8]) {
        let p = &mut self.props;
        let v = b.byte(0);
        let on = Some(v != 0);
        let n = tw(b);
        match op {
            0x2403 | 0x2461 => p.alignment = Some(alignment(v)),
            0x2405 => p.keep_together = on,
            0x2406 => p.keep_with_next = on,
            0x2407 => p.page_break_before = on,
            0x260a | 0x460b => {
                let l = self.list.get_or_insert(ListRef { list: ListId(0), level: 0, restart: None });
                if op == 0x260a { l.level = v.min(8) } else { l.list = ListId(u32::from(b.word(0))) }
            }
            0xc60d | 0xc615 => p.tabs = Some(tabs(b, op == 0xc615)),
            0x840e | 0x845d => p.indent_end = Some(n),
            0x840f | 0x845e => p.indent_start = Some(n),
            0x8411 | 0x8460 => p.indent_first = Some(n),
            0x6412 => {
                p.line_spacing = Some(if b.word(2) != 0 {
                    LineSpacing::Proportional(n.abs().to_twips() as f64 / 240.)
                } else if n < Length::ZERO {
                    LineSpacing::Exact(n.abs())
                } else {
                    LineSpacing::AtLeast(n)
                })
            }
            0xa413 => p.space_before = Some(n),
            0xa414 => p.space_after = Some(n),
            0x2416 | 0x6649 => self.table = v != 0,
            0x2417 | 0x244c => self.row = v != 0,
            0x242a => p.hyphenate = Some(v == 0),
            0x2431 => {
                p.orphans = Some(if v == 0 { 0 } else { 2 });
                p.widows = p.orphans
            }
            0x2640 => p.outline_level = Some(if v < 9 { v + 1 } else { 0 }),
            0x2441 => p.right_to_left = on,
            0x246d => p.contextual_spacing = on,
            0x442d | 0xc64d => p.shading = Some(shading(b)),
            0x6424..=0x6428 | 0xc64e..=0xc652 => {
                side(p.borders.get_or_insert_default(), op - if op < 0x8000 { 0x6424 } else { 0xc64e }, border(b))
            }
            _ => (),
        }
    }
}

pub fn id(n: u16) -> StyleId {
    match n {
        0 => StyleId::normal(),
        1..=9 => StyleId::heading(n as u8),
        _ => StyleId(format!("Doc{n}")),
    }
}
#[derive(Default)]
pub struct Chp {
    pub props: CharProps,
    pub style: Option<StyleId>,
    pub pic: Option<usize>,
    pub change: Option<RevisionKind>,
    pub author: usize,
    pub date: String,
}
impl Chp {
    pub fn direct(&mut self, op: u16, b: &[u8], fonts: &[String], sheet: &StyleSheet, para: &StyleId) -> Result<()> {
        if b.byte(0) == 129 && (0x835..=0x83c).contains(&op) {
            let read = |p: &CharProps| match op {
                0x835 => p.bold,
                0x836 => p.italic,
                0x837 => p.strike,
                0x838 => p.outline,
                0x839 => p.shadow,
                0x83a => p.small_caps,
                0x83b => p.all_caps,
                _ => p.hidden,
            };
            for root in self.style.iter().chain(std::iter::once(para)) {
                let mut next = Some(root);
                for _ in 0..32 {
                    let Some(style) = next.and_then(|key| sheet.styles.get(key)) else {
                        next = None;
                        break;
                    };
                    if let Some(value) = read(&style.char) {
                        self.apply(op, &[u8::from(!value)], fonts);
                        return Ok(());
                    }
                    next = style.based_on.as_ref();
                }
                if next.is_some() {
                    return Err(limit());
                }
            }
        }
        self.apply(op, b, fonts);
        Ok(())
    }
    pub fn apply(&mut self, op: u16, b: &[u8], fonts: &[String]) {
        let p = &mut self.props;
        let v = b.byte(0);
        let n = b.word(0);
        let on = (v != 128).then_some(matches!(v, 1 | 129));
        let font = || fonts.get(n as usize).cloned();
        match op {
            0x800 | 0x801 if v != 0 => self.change = Some(if op == 0x800 { RevisionKind::Deletion } else { RevisionKind::Insertion }),
            0x4804 | 0x4863 => self.author = n as usize,
            0x6805 | 0x6864 => {
                let t = b.long(0);
                self.date =
                    format!("{:04}-{:02}-{:02}T{:02}:{:02}:00", 1900 + (t >> 20 & 511), t >> 16 & 15, t >> 11 & 31, t >> 6 & 31, t & 63)
            }
            0x6a03 => self.pic = Some(b.long(0)),
            0x4a30 => self.style = Some(id(n)),
            0x835 => p.bold = on,
            0x836 => p.italic = on,
            0x837 => p.strike = on,
            0x838 => p.outline = on,
            0x839 => p.shadow = on,
            0x83a => p.small_caps = on,
            0x83b => p.all_caps = on,
            0x83c => p.hidden = on,
            0x2a53 => p.double_strike = on,
            0x2a3e => {
                let style = match v {
                    0 => UnderlineStyle::None,
                    3 => UnderlineStyle::Double,
                    4 => UnderlineStyle::Dotted,
                    6 => UnderlineStyle::Thick,
                    7 => UnderlineStyle::Dashed,
                    9 => UnderlineStyle::DotDash,
                    10 => UnderlineStyle::DotDotDash,
                    11 => UnderlineStyle::Wave,
                    39 => UnderlineStyle::LongDash,
                    _ => UnderlineStyle::Single,
                };
                p.underline = Some(Underline { style, words_only: v == 2, color: p.underline.and_then(|u| u.color) })
            }
            0x6877 => p.underline.get_or_insert(Underline { style: UnderlineStyle::Single, color: None, words_only: false }).color = rgb(b),
            0x8840 => p.spacing = Some(tw(b)),
            0x2a42 => p.color = Some(palette(v)),
            0x6870 => p.color = Some(rgb(b)),
            0x2a0c => p.highlight = Some(palette(v)),
            0xca71 | 0x4866 => p.highlight = Some(shading(b).fill),
            0x4a43 => p.size = Some(Length::pt(f64::from(n) / 2.)),
            0x2a48 => {
                p.position = Some(match v {
                    1 => VerticalPosition::Superscript,
                    2 => VerticalPosition::Subscript,
                    _ => VerticalPosition::Baseline,
                })
            }
            0x484b => p.kerning = Some(n != 0),
            0x4a4f => p.font = font(),
            0x4a50 => p.font_asian = font(),
            0x4a51 if p.font.is_none() => p.font = font(),
            0x4a5e => p.font_complex = font(),
            0x4852 => p.scale = Some(f64::from(n) / 100.),
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inherited_toggles() -> Result<()> {
        let mut c = Chp::default();
        let sheet = StyleSheet::built_in();
        c.direct(0x835, &[129], &[], &sheet, &StyleId::heading(1))?;
        assert_eq!(c.props.bold, Some(false));
        c.direct(0x835, &[128], &[], &sheet, &StyleId::heading(1))?;
        assert_eq!(c.props.bold, None);
        c.direct(0x835, &[129], &[], &sheet, &StyleId::normal())?;
        assert_eq!(c.props.bold, Some(true));
        Ok(())
    }
    #[test]
    fn fixed_and_variable_operands() {
        let bytes = [0x35, 8, 1, 0x08, 0xd6, 3, 0, 9, 8, 0x43, 0x4a, 28, 0, 0x71, 0xca, 30];
        let ops = sprms(&bytes).collect::<Vec<_>>();
        assert_eq!(ops.len(), 3);
        assert_eq!(ops[1], (0xd608, &[9, 8][..]));
        assert_eq!(ops[2], (0x4a43, &[28, 0][..]));
    }
}
