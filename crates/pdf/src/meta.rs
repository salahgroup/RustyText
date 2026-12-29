//! Document information.

use krilla::metadata::{DateTime, Metadata as PdfMetadata};
use rt_core::Language;
use rt_document::Metadata;

/// PDF/A limits strings to 32767 bytes.
const MAX_CHARS: usize = 4000;

pub fn metadata(meta: &Metadata, language: Option<&Language>) -> PdfMetadata {
    let short = |s: &str| s.chars().filter(|c| !c.is_control()).take(MAX_CHARS).collect::<String>();
    let subject = if meta.subject.is_empty() { &meta.description } else { &meta.subject };
    let authors = if meta.author.is_empty() { Vec::new() } else { vec![short(&meta.author)] };
    let mut out = PdfMetadata::new()
        .title(short(&meta.title))
        .description(short(subject))
        .authors(authors)
        .keywords(meta.keywords.iter().take(100).map(|k| short(k)).filter(|k| !k.is_empty()).collect())
        .creator("RustyText".into())
        .producer("RustyText".into());
    if let Some(tag) = language.map(|l| l.0.as_str()).filter(|t| is_language(t)) {
        out = out.language(tag.to_owned());
    }
    // PDF/A requires a date.
    let date = date(&meta.modified).or_else(|| date(&meta.created)).or_else(now);
    out.creation_date(date.unwrap_or_else(|| DateTime::new(1970).month(1).day(1)))
}

fn is_language(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 35 && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Reads an RFC 3339 date.
fn date(text: &str) -> Option<DateTime> {
    let number = |from: usize, len: usize| text.get(from..from + len)?.parse::<u16>().ok();
    let small = |from: usize, max: u16| number(from, 2).filter(|n| *n <= max).and_then(|n| u8::try_from(n).ok());
    let mut date = DateTime::new(number(0, 4)?).month(small(5, 12).filter(|m| *m > 0)?).day(small(8, 31).filter(|d| *d > 0)?);
    let (Some(hour), Some(minute)) = (small(11, 23), small(14, 59)) else { return Some(date) };
    date = date.hour(hour).minute(minute).second(small(17, 59).unwrap_or(0));
    let rest = text.get(19..).unwrap_or("").trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let zone = |from: usize, max: u8| rest.get(from..from + 2)?.parse::<u8>().ok().filter(|n| *n <= max);
    match (rest.get(..1), zone(1, 23), zone(4, 59)) {
        (Some("Z" | "z"), ..) => date = date.utc_offset_hour(0).utc_offset_minute(0),
        (Some(sign @ ("+" | "-")), Some(h), Some(m)) => {
            let h = i8::try_from(h).ok()?;
            date = date.utc_offset_hour(if sign == "-" { -h } else { h }).utc_offset_minute(m);
        }
        _ => {}
    }
    Some(date)
}

/// The web build has no clock of its own.
#[cfg(target_arch = "wasm32")]
fn now() -> Option<DateTime> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn now() -> Option<DateTime> {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(from_unix(seconds))
}

/// Civil date of a count of seconds since 1970, by the usual 400-year cycle arithmetic.
#[cfg(not(target_arch = "wasm32"))]
fn from_unix(seconds: u64) -> DateTime {
    let days = seconds / 86_400 + 719_468;
    let day_of_era = days % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // Months counted from March.
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + days / 146_097 * 400 + u64::from(month <= 2);
    let time = seconds % 86_400;
    DateTime::new(year as u16)
        .month(month as u8)
        .day(day as u8)
        .hour((time / 3600) as u8)
        .minute((time / 60 % 60) as u8)
        .second((time % 60) as u8)
        .utc_offset_hour(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read() {
        let full = DateTime::new(2026).month(3).day(9).hour(14).minute(5).second(7);
        assert_eq!(date("2026-03-09T14:05:07"), Some(full));
        assert_eq!(date("2026-03-09T14:05:07.25-03:30"), Some(full.utc_offset_hour(-3).utc_offset_minute(30)));
        assert_eq!(date("2026-03-09T14:05:07Z"), Some(full.utc_offset_hour(0).utc_offset_minute(0)));
        assert_eq!(date("2026-03-09"), Some(DateTime::new(2026).month(3).day(9)));
        assert_eq!(date("2026-13-09"), None);
        assert_eq!(date("é026-03-09"), None);
    }

    #[test]
    fn the_clock_gives_a_civil_date() {
        let expected = DateTime::new(2024).month(2).day(29).hour(23).minute(59).second(59).utc_offset_hour(0);
        assert_eq!(from_unix(1_709_251_199), expected);
    }
}
