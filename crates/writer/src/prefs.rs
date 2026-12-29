//! What is remembered from one run to the next.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const RECENT: usize = 10;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub language: String,
    /// `None` follows the system.
    pub dark: Option<bool>,
    pub sidebar: bool,
    pub ruler: bool,
    pub recent: Vec<PathBuf>,
    pub spelling: bool,
    pub autocorrect: bool,
    /// Words added to the dictionary, with their language.
    pub personal: Vec<(String, String)>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            language: "fr".into(),
            dark: None,
            sidebar: true,
            ruler: true,
            recent: Vec::new(),
            spelling: true,
            autocorrect: true,
            personal: Vec::new(),
        }
    }
}

impl Prefs {
    pub fn remember(&mut self, path: PathBuf) {
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(RECENT);
    }
}

/// Current moment in UTC: days since 1970 and minutes since midnight.
pub fn now() -> (i64, u32) {
    let seconds = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    ((seconds / 86_400) as i64, (seconds % 86_400 / 60) as u32)
}

/// RFC 3339 text of a moment given as by [`now`].
pub fn timestamp((days, minutes): (i64, u32)) -> String {
    // Civil date from a day count, in the proleptic Gregorian calendar.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:00Z", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_written() {
        assert_eq!(timestamp((0, 0)), "1970-01-01T00:00:00Z");
        assert_eq!(timestamp((20_816, 605)), "2026-12-29T10:05:00Z");
        assert_eq!(timestamp((19_782, 0)), "2024-02-29T00:00:00Z");
    }

    #[test]
    fn recent_files_do_not_repeat() {
        let mut prefs = Prefs::default();
        for name in ["a", "b", "a"] {
            prefs.remember(name.into());
        }
        assert_eq!(prefs.recent, [PathBuf::from("a"), PathBuf::from("b")]);
    }
}
