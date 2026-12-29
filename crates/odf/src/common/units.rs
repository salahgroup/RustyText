//! Lengths, percentages and colours as OpenDocument writes them.

use rt_core::{Color, Length};

/// Largest length accepted, about one kilometre: sums of a few of them cannot overflow.
const MAX_EMU: f64 = 3.6e10;

pub fn parse_length(text: &str) -> Option<Length> {
    let text = text.trim();
    let split = text.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))?;
    let (number, unit) = text.split_at(split);
    let per_unit = match unit {
        "cm" => 360_000.0,
        "mm" => 36_000.0,
        "in" | "inch" => 914_400.0,
        "pt" => 12_700.0,
        "pc" => 152_400.0,
        "px" => 9_525.0,
        _ => return None,
    };
    let emu = number.parse::<f64>().ok()? * per_unit;
    (emu.abs() <= MAX_EMU).then(|| Length(emu.round() as i64))
}

/// Centimetres with enough decimals to read back the same number of EMU.
pub fn length(value: Length) -> String {
    format!("{}cm", number(value.to_cm(), 7))
}

/// Shortest decimal form with at most `decimals` places.
pub fn number(value: f64, decimals: usize) -> String {
    let mut s = format!("{value:.decimals$}");
    if s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    if s == "-0" { "0".into() } else { s }
}

/// `50%` gives 0.5.
pub fn parse_percent(text: &str) -> Option<f64> {
    let v = text.trim().strip_suffix('%')?.parse::<f64>().ok()?;
    (v.is_finite() && v.abs() <= 100_000.0).then_some(v / 100.0)
}

pub fn percent(share: f64) -> String {
    format!("{}%", number(share * 100.0, 4))
}

pub fn color(value: Color) -> String {
    format!("#{}", value.to_hex())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_round_trip_to_the_emu() {
        for emu in [0, 1, -7, 635, 12_700, 451_485, 7_560_057] {
            assert_eq!(parse_length(&length(Length(emu))), Some(Length(emu)));
        }
        assert_eq!(parse_length("1in"), Some(Length::inches(1.0)));
        assert_eq!(parse_length("12pt"), Some(Length::pt(12.0)));
        assert_eq!((parse_length("9e99cm"), parse_length("cm"), parse_length("1")), (None, None, None));
        assert_eq!(parse_percent("58%"), Some(0.58));
    }
}
