//! Values of OOXML attributes: booleans, measures and percentages, in both conformance classes.

use rt_core::{Color, Length};
use rt_document::Table;

/// Largest length taken from a file, about 2.5 km, so that sums cannot overflow.
const MAX_EMU: f64 = 2.4e12;

/// Room left of the text in the first cell. Before Word 2013, `w:tblInd` places that text, not the edge of the table.
pub(crate) fn leading_margin(table: &Table) -> Length {
    let cell = table.rows.first().and_then(|r| r.cells.first()).and_then(|c| c.padding);
    cell.or(table.props.padding).map_or(Length::twips(108), |p| p.left)
}

/// `ST_OnOff`; a missing value means true.
/// Line widths a border of this style spans: `w:sz` gives one line, the model the whole band.
pub(crate) fn border_lines(style: rt_document::BorderStyle) -> f64 {
    match style {
        rt_document::BorderStyle::Double => 3.0,
        rt_document::BorderStyle::Triple => 5.0,
        _ => 1.0,
    }
}

pub(crate) fn on(value: Option<&str>) -> bool {
    !matches!(value, Some("0" | "false" | "off"))
}

/// A finite number, ignoring a trailing unit.
pub(crate) fn number(value: &str) -> Option<f64> {
    value.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// An integer, accepting the decimals some writers emit.
pub(crate) fn int(value: &str) -> Option<i64> {
    number(value).map(|v| v.clamp(-1e15, 1e15).round() as i64)
}

/// A measure: a bare number in `unit`, or a strict universal measure such as `12.5pt`.
pub(crate) fn measure(value: &str, unit: i64) -> Option<Length> {
    let value = value.trim();
    let (digits, per) = [("pt", 12_700.0), ("pc", 152_400.0), ("pi", 152_400.0), ("in", 914_400.0), ("cm", 360_000.0), ("mm", 36_000.0)]
        .iter()
        .find_map(|(suffix, per)| value.strip_suffix(suffix).map(|v| (v, *per)))
        .unwrap_or((value, unit as f64));
    number(digits).map(|v| Length((v * per).clamp(-MAX_EMU, MAX_EMU).round() as i64))
}

/// Twips or universal measure.
pub(crate) fn twips(value: &str) -> Option<Length> {
    measure(value, Length::PER_TWIP)
}

/// EMU or universal measure.
pub(crate) fn emu(value: &str) -> Option<Length> {
    measure(value, 1)
}

/// Half points or universal measure.
pub(crate) fn half_points(value: &str) -> Option<Length> {
    measure(value, Length::PER_POINT / 2)
}

/// A share from 0 to 1: `50%` in strict files, otherwise a number divided by `whole`.
pub(crate) fn share(value: &str, whole: f64) -> Option<f64> {
    match value.strip_suffix('%') {
        Some(v) => number(v).map(|v| v / 100.0),
        None => number(value).map(|v| v / whole),
    }
}

/// `RRGGBB`, possibly with `#` and a trailing VML index such as `#ff0000 [3204]`.
pub(crate) fn hex(value: &str) -> Option<Color> {
    Color::from_hex(value.split_whitespace().next()?)
}

/// Upper-case hexadecimal, as Word writes it.
pub(crate) fn hex_out(color: Color) -> String {
    color.to_hex().to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_conformance_classes_are_read() {
        assert_eq!(twips("240"), Some(Length::pt(12.0)));
        assert_eq!(twips("12pt"), Some(Length::pt(12.0)));
        assert_eq!(half_points("24"), Some(Length::pt(12.0)));
        assert_eq!(share("50%", 5000.0), Some(0.5));
        assert_eq!(share("2500", 5000.0), Some(0.5));
        assert_eq!(number("NaN"), None);
        assert_eq!(twips("1e300"), Some(Length(2_400_000_000_000)));
        assert!(!on(Some("off")) && on(None));
    }
}
