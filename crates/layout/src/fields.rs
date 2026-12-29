//! Text shown by the fields of a paragraph.

use crate::Options;
use crate::numbering::Numbers;
use crate::text::Values;
use rt_core::{NodeId, Rect, Size};
use rt_document::{Document, Field, FieldKind, Inline, NumberFormat, Paragraph};
use std::collections::HashMap;

/// What is known of pages when a paragraph is measured.
#[derive(Clone, Copy, Default)]
pub(crate) struct PageContext<'a> {
    /// Number printed on the current page and the format of its section.
    pub number: u32,
    pub format: Option<NumberFormat>,
    /// Number of pages found by the previous pass.
    pub count: u32,
    /// Page number of each bookmark, from the previous pass.
    pub bookmark_pages: Option<&'a HashMap<String, String>>,
    /// Size of the page and room between its margins, for the drawings floating outside the body text.
    pub sheet: (Size, Rect),
}

/// Facts the values of one paragraph depend on beyond the paragraph itself.
#[derive(Default, Clone, Copy)]
pub(crate) struct Used {
    pub count: bool,
    pub bookmark_pages: bool,
}

pub(crate) fn values(
    doc: &Document,
    options: &Options,
    numbers: &Numbers,
    page: &PageContext<'_>,
    p: &Paragraph,
    used: &mut Used,
) -> Values {
    let label = numbers.labels.get(&p.id).cloned();
    let inlines = p
        .inlines
        .iter()
        .enumerate()
        .map(|(index, inline)| match inline {
            Inline::Field(field) => Some(value(doc, options, numbers, page, (p.id, index), field, used)),
            Inline::Note(id) => numbers.notes.get(id).cloned(),
            _ => None,
        })
        .collect();
    Values { label, inlines }
}

fn value(
    doc: &Document,
    options: &Options,
    numbers: &Numbers,
    page: &PageContext<'_>,
    at: (NodeId, usize),
    field: &Field,
    used: &mut Used,
) -> String {
    let stored = || field.result.clone();
    match &field.kind {
        FieldKind::PageNumber { format, offset } => {
            let number = i64::from(page.number) + i64::from(*offset);
            let number = u32::try_from(number).unwrap_or(0);
            format.or(page.format).unwrap_or(NumberFormat::Decimal).write(number)
        }
        FieldKind::PageCount => {
            used.count = true;
            page.count.max(1).to_string()
        }
        FieldKind::Date { format, fixed: false } | FieldKind::Time { format, fixed: false } => date_time(options.now, format),
        FieldKind::Date { .. } | FieldKind::Time { .. } | FieldKind::Custom { .. } => stored(),
        FieldKind::Author => doc.meta.author.clone(),
        FieldKind::Title => doc.meta.title.clone(),
        FieldKind::Subject => doc.meta.subject.clone(),
        FieldKind::FileName { with_path } => match &options.file_name {
            Some(name) if *with_path => name.clone(),
            Some(name) => name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned(),
            None => stored(),
        },
        FieldKind::Chapter { level } => numbers.chapter(at.0, *level).map_or_else(stored, str::to_owned),
        FieldKind::Reference { bookmark, page: true } => {
            used.bookmark_pages = true;
            page.bookmark_pages.and_then(|m| m.get(bookmark)).cloned().unwrap_or_else(stored)
        }
        FieldKind::Reference { bookmark, .. } => numbers.bookmarks.get(bookmark).cloned().unwrap_or_else(stored),
        FieldKind::Sequence { .. } => numbers.sequences.get(&at).cloned().unwrap_or_else(stored),
    }
}

/// Year, month and day of a number of days since 1970-01-01 (proleptic Gregorian calendar).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days.clamp(-1_000_000, 3_000_000) + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted + 2) / 5 + 1) as u32;
    let month = (if shifted < 10 { shifted + 3 } else { shifted - 9 }) as u32;
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// Applies OOXML picture letters: `d M y H h m s`, `AM/PM`, and text between quotes.
fn date_time((days, minutes): (i64, u32), picture: &str) -> String {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let (year, month, day) = civil(days);
    let (hour, minute) = ((minutes / 60) % 24, minutes % 60);
    let half = picture.contains("AM/PM") || picture.contains("am/pm");
    let weekday = DAYS.get((days.rem_euclid(7) as usize + 4) % 7).copied().unwrap_or_default();
    let month_name = MONTHS.get(month as usize - 1).copied().unwrap_or_default();
    let chars: Vec<char> = picture.chars().take(256).collect();
    let (mut out, mut i) = (String::new(), 0);
    while let Some(&c) = chars.get(i) {
        if chars.get(i..i + 5).is_some_and(|s| s.iter().collect::<String>().eq_ignore_ascii_case("AM/PM")) {
            out.push_str(if hour < 12 { "AM" } else { "PM" });
            i += 5;
            continue;
        }
        if c == '\'' {
            let quoted = chars.iter().skip(i + 1).take_while(|&&c| c != '\'');
            let length = quoted.clone().count();
            out.extend(quoted);
            i += length + 2;
            continue;
        }
        let n = chars.iter().skip(i).take_while(|&&x| x == c).count();
        let pad = |v: u32| if n > 1 { format!("{v:02}") } else { v.to_string() };
        match c {
            'd' if n >= 4 => out.push_str(weekday),
            'd' if n == 3 => out.extend(weekday.chars().take(3)),
            'd' => out.push_str(&pad(day)),
            'M' if n >= 4 => out.push_str(month_name),
            'M' if n == 3 => out.extend(month_name.chars().take(3)),
            'M' => out.push_str(&pad(month)),
            'y' if n > 2 => out.push_str(&format!("{year:04}")),
            'y' => out.push_str(&format!("{:02}", year.rem_euclid(100))),
            'H' => out.push_str(&pad(hour)),
            'h' => out.push_str(&pad(if half || hour > 12 { (hour + 11) % 12 + 1 } else { hour })),
            'm' => out.push_str(&pad(minute)),
            's' => out.push_str(&pad(0)),
            _ => out.extend(std::iter::repeat_n(c, n)),
        }
        i += n.max(1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_the_picture() {
        // 2026-12-29 14:05, a Tuesday.
        let now = (20_816, 14 * 60 + 5);
        assert_eq!(date_time(now, "dd/MM/yyyy HH:mm"), "29/12/2026 14:05");
        assert_eq!(date_time(now, "dddd d MMMM yy, h:mm AM/PM 'ok'"), "Tuesday 29 December 26, 2:05 PM ok");
    }
}
