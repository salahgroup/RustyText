use crate::binary::{bad, limit};
use rt_core::Result;
use rt_document::*;

pub struct Parsed {
    pub consumed: usize,
    pub value: Option<Field>,
    pub link: Option<String>,
}

// A nested or multi-paragraph result stays in the normal text flow.
pub fn parse(units: &[u16]) -> Result<Parsed> {
    let mut split = None;
    let mut end = None;
    let mut depth = 0;
    for (i, u) in units.iter().enumerate().skip(1).take(65536) {
        match *u {
            19 if split.is_some() => break,
            19 => {
                depth += 1;
                if depth > 32 {
                    return Err(limit());
                }
            }
            20 if depth == 0 => split = Some(i),
            21 if depth == 0 => {
                end = Some(i);
                break;
            }
            21 => depth -= 1,
            _ => (),
        }
    }
    let stop = split.or(end).ok_or_else(bad)?;
    let code = String::from_utf16_lossy(units.get(1..stop).ok_or_else(bad)?);
    let code = code.trim_matches(|c: char| c.is_control() || c.is_whitespace());
    let mut parsed = Parsed { consumed: stop + 1, value: None, link: None };
    if code.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("HYPERLINK")) && split.is_some() {
        let arg = code.get(9..).unwrap_or_default().trim();
        let url = if let Some(name) = arg.strip_prefix(r"\l") { format!("#{}", argument(name)) } else { argument(arg) };
        parsed.link = Some(url);
    } else if let Some(end) = end {
        let result = String::from_utf16_lossy(units.get(stop + 1..end).unwrap_or_default());
        parsed.consumed = end + 1;
        parsed.value = Some(Field { kind: field(code), result });
    }
    Ok(parsed)
}

fn argument(s: &str) -> String {
    let s = s.trim();
    if let Some(v) = s.strip_prefix('"') {
        v.split('"').next().unwrap_or_default().into()
    } else {
        s.split_whitespace().next().unwrap_or_default().into()
    }
}
fn field(code: &str) -> FieldKind {
    let (name, args) = code.split_once(' ').unwrap_or((code, ""));
    match name.to_ascii_uppercase().as_str() {
        "PAGE" => FieldKind::PageNumber { format: None, offset: 0 },
        "NUMPAGES" => FieldKind::PageCount,
        "TITLE" => FieldKind::Title,
        "SUBJECT" => FieldKind::Subject,
        "AUTHOR" => FieldKind::Author,
        "FILENAME" => FieldKind::FileName { with_path: args.contains("\\p") },
        "DATE" | "CREATEDATE" | "SAVEDATE" => {
            FieldKind::Date { format: argument(args.trim_start_matches("\\@")), fixed: !name.eq_ignore_ascii_case("DATE") }
        }
        "TIME" => FieldKind::Time { format: argument(args.trim_start_matches("\\@")), fixed: false },
        "REF" | "PAGEREF" => FieldKind::Reference { bookmark: argument(args), page: name.eq_ignore_ascii_case("PAGEREF") },
        "SEQ" => FieldKind::Sequence { name: argument(args), format: NumberFormat::Decimal },
        _ => FieldKind::Custom { code: code.into() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(s: &str) -> Result<Parsed> {
        parse(&s.encode_utf16().collect::<Vec<_>>())
    }
    #[test]
    fn nested_results() -> Result<()> {
        let outer = read("\x13 TOC \x14first\x13 PAGE \x142\x15\x15")?;
        assert_eq!(outer.consumed, 7);
        assert!(outer.value.is_none());
        assert!(read("\x13 TOC \x14first")?.value.is_none());
        assert!(read("\x13 PAGE").is_err());
        Ok(())
    }
    #[test]
    fn references_and_urls() -> Result<()> {
        let field = read("\x13 PAGEREF section \x14vi\x15")?.value.ok_or_else(bad)?;
        assert_eq!(field.result, "vi");
        assert_eq!(field.kind, FieldKind::Reference { bookmark: "section".into(), page: true });
        let local = read("\x13 HYPERLINK \\l \"home\" \x14click\x15")?;
        assert_eq!(local.link.as_deref(), Some("#home"));
        Ok(())
    }
}
