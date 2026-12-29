use crate::binary::*;
use rt_document::Metadata;

pub fn summary(b: &[u8]) -> Metadata {
    let mut m = Metadata::default();
    let Some(s) = b.get(b.long(44)..) else { return m };
    let mut encoding = encoding_rs::WINDOWS_1252;
    for i in 0..s.long(4).min(256) {
        let k = s.long(8 + i * 8);
        let Some(v) = s.get(s.long(12 + i * 8)..) else { continue };
        if k == 1 {
            encoding = encoding_rs::Encoding::for_label(format!("windows-{}", v.word(4)).as_bytes()).unwrap_or(encoding);
            continue;
        }
        if k == 10 && v.long(0) == 64 {
            let t = v.long(4) as u64 | ((v.long(8) as u64) << 32);
            m.editing_minutes = (t / 600_000_000) as u32;
            continue;
        }
        let n = v.long(4);
        if n > 8192 {
            continue;
        }
        let value = match v.long(0) {
            30 => encoding.decode_without_bom_handling(v.part(8, n).unwrap_or_default()).0.into_owned(),
            31 => v.part(8, n * 2).unwrap_or_default().wide(),
            _ => continue,
        };
        let value = value.trim_end_matches('\0');
        match k {
            2 => m.title = value.into(),
            3 => m.subject = value.into(),
            4 => m.author = value.into(),
            5 => m.keywords = value.split([',', ';']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect(),
            6 => m.description = value.into(),
            8 => m.last_author = value.into(),
            9 => m.revision = value.parse().unwrap_or_default(),
            _ => (),
        }
    }
    m
}
