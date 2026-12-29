use crate::{binary::*, format::*};
use rt_core::{Length, Result};
use rt_document::*;
use std::collections::BTreeMap;

pub fn fonts(f: &File) -> Result<Vec<String>> {
    let mut b = f.part(15)?;
    if b.is_empty() {
        return Ok(vec![]);
    }
    let count = take(&mut b, 4)?.word(0);
    if count > 4096 {
        return Err(limit());
    }
    (0..count)
        .map(|_| {
            let size = b.byte(0) as usize + 1;
            let v = take(&mut b, size)?.get(40..).ok_or_else(bad)?;
            Ok(v.wide().split('\0').next().unwrap_or_default().into())
        })
        .collect()
}

pub fn styles(f: &File, fonts: &[String]) -> Result<StyleSheet> {
    let mut b = f.part(1)?;
    if b.is_empty() {
        return Ok(StyleSheet::built_in());
    }
    let n = take(&mut b, 2)?.word(0);
    let header = take(&mut b, n as usize)?;
    let base = header.word(2) as usize;
    let mut sheet = StyleSheet::default();
    sheet.default_char.font = fonts.get(header.word(12) as usize).cloned();
    sheet.default_char.size = Some(Length::pt(10.));
    if header.word(0) > 4096 {
        return Err(limit());
    }
    for i in 0..header.word(0) {
        let size = take(&mut b, 2)?.word(0);
        if size == 0 {
            continue;
        }
        let mut data = take(&mut b, size as usize)?;
        let info = take(&mut data, base)?;
        let parent = info.word(2) >> 4;
        let next = info.word(4) >> 4;
        let kind = match info.byte(2) & 15 {
            1 => StyleKind::Paragraph,
            2 => StyleKind::Character,
            3 => StyleKind::Table,
            _ => continue,
        };
        let mut style = Style::new(&xst(&mut data)?, kind);
        style.based_on = (parent != 4095 && parent != i).then(|| id(parent));
        style.next = (next != 4095).then(|| id(next));
        style.built_in = info.word(0) & 4095 < 4094;
        style.hidden = info.byte(8) & 1 != 0;
        take(&mut data, 2)?;
        let mut pap = Pap::default();
        let mut chp = Chp::default();
        for j in 0..(info.byte(4) & 15).min(if kind == StyleKind::Character { 1 } else { 2 }) {
            let n = take(&mut data, 2)?.word(0) as usize;
            let mut props = take(&mut data, n)?;
            if j == 0 && kind == StyleKind::Paragraph && n >= 2 {
                take(&mut props, 2)?;
            }
            for (op, v) in sprms(props) {
                pap.apply(op, v);
                chp.apply(op, v, fonts);
            }
            if n % 2 == 1 && !data.is_empty() {
                take(&mut data, 1)?;
            }
        }
        style.list = pap.list;
        style.para = pap.props;
        style.char = chp.props;
        sheet.styles.insert(id(i), style);
    }
    Ok(sheet)
}

pub fn numbering(v: u8) -> NumberFormat {
    match v {
        1 => NumberFormat::UpperRoman,
        2 => NumberFormat::LowerRoman,
        3 => NumberFormat::UpperLetter,
        4 => NumberFormat::LowerLetter,
        5 => NumberFormat::Ordinal,
        22 => NumberFormat::DecimalZero,
        255 => NumberFormat::None,
        _ => NumberFormat::Decimal,
    }
}

fn level(b: &mut &[u8], fonts: &[String]) -> Result<ListLevel> {
    let h = take(b, 28)?;
    let mut p = Pap::default();
    let mut c = Chp::default();
    for (op, v) in sprms(take(b, h.byte(25) as usize)?) {
        p.apply(op, v)
    }
    for (op, v) in sprms(take(b, h.byte(24) as usize)?) {
        c.apply(op, v, fonts)
    }
    let text = xst(b)?;
    let marker = match h.byte(4) {
        255 => Marker::None,
        23 => Marker::Bullet(text.replace('\u{f0b7}', "•")),
        n => {
            let mut template = String::new();
            for ch in text.chars() {
                if ch < '\t' {
                    template.push('%');
                    template.push(char::from(b'1' + ch as u8))
                } else {
                    template.push(ch)
                }
            }
            Marker::Number { format: numbering(n), template }
        }
    };
    Ok(ListLevel { start: h.long(0) as u32, marker, para: p.props, char: c.props, gap: Length::ZERO })
}

pub fn lists(f: &File, fonts: &[String]) -> Result<BTreeMap<ListId, ListDef>> {
    let mut out = BTreeMap::new();
    let h = f.part(73)?;
    if h.is_empty() {
        return Ok(out);
    }
    let count = h.word(0) as usize;
    if count > 512 {
        return Err(limit());
    }
    let mut b = f.table.get(f.offset(73)..).ok_or_else(bad)?;
    let records = take(&mut b, 2 + 28 * count)?;
    let mut defs = BTreeMap::new();
    for i in 0..count {
        let rec = records.part(2 + i * 28, 28)?;
        let levels = (0..if rec.byte(26) & 1 != 0 { 1 } else { 9 }).map(|_| level(&mut b, fonts)).collect::<Result<_>>()?;
        defs.insert(rec.long(0), ListDef { name: None, levels });
    }
    let mut lf = f.part(74)?;
    let n = lf.long(0);
    if n > 512 {
        return Err(limit());
    }
    if n == 0 {
        return Ok(defs.into_values().enumerate().map(|(i, d)| (ListId(i as u32 + 1), d)).collect());
    }
    let overrides = take(&mut lf, 4 + n * 16)?;
    for i in 0..n {
        let o = overrides.part(4 + i * 16, 16)?;
        let mut def = defs.get(&o.long(0)).cloned().unwrap_or_default();
        take(&mut lf, 4)?;
        for _ in 0..o.byte(12) {
            let v = take(&mut lf, 8)?;
            let flags = v.byte(4);
            let l = def.levels.get_mut((flags & 15) as usize).ok_or_else(bad)?;
            if flags & 32 != 0 {
                *l = level(&mut lf, fonts)?
            }
            if flags & 16 != 0 {
                l.start = v.long(0) as u32
            }
        }
        out.insert(ListId(i as u32 + 1), def);
    }
    Ok(out)
}
