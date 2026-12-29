use skrifa::instance::{LocationRef, Size};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider};

const USE_TYPO_METRICS: u16 = 1 << 7;

/// Vertical measures in font units; descents and depths are positive downwards.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct FontMetrics {
    pub units_per_em: f64,
    pub ascent: f64,
    pub descent: f64,
    /// Extra space between lines asked by the font.
    pub line_gap: f64,
    /// Top of the underline, below the baseline.
    pub underline_depth: f64,
    pub underline_size: f64,
    /// Top of the strike-through line, above the baseline.
    pub strike_height: f64,
    pub strike_size: f64,
    pub x_height: f64,
}

impl FontMetrics {
    pub(crate) fn read(font: &FontRef<'_>) -> Self {
        let m = font.metrics(Size::unscaled(), LocationRef::default());
        let upem = f64::from(m.units_per_em.max(1));
        let mut out = Self {
            units_per_em: upem,
            ascent: f64::from(m.ascent),
            descent: -f64::from(m.descent),
            line_gap: f64::from(m.leading).max(0.0),
            underline_depth: m.underline.map_or(upem * 0.1, |d| -f64::from(d.offset)),
            underline_size: m.underline.map_or(upem * 0.05, |d| f64::from(d.thickness)),
            strike_height: m.strikeout.map_or(upem * 0.3, |d| f64::from(d.offset)),
            strike_size: m.strikeout.map_or(upem * 0.05, |d| f64::from(d.thickness)),
            x_height: m.x_height.map_or(upem * 0.5, f64::from),
        };
        // Line height as GDI defines it from the Windows values, which is what LibreOffice shows:
        // the leading is what `hhea` asks for beyond them.
        if let Ok(os2) = font.os2() {
            let (top, bottom) = (f64::from(os2.us_win_ascent()), f64::from(os2.us_win_descent()));
            if os2.fs_selection().bits() & USE_TYPO_METRICS != 0 {
                out.ascent = f64::from(os2.s_typo_ascender());
                out.descent = -f64::from(os2.s_typo_descender());
                out.line_gap = f64::from(os2.s_typo_line_gap()).max(0.0);
            } else if top + bottom > 0.0 {
                out.line_gap = (out.ascent + out.descent + out.line_gap - top - bottom).max(0.0);
                (out.ascent, out.descent) = (top, bottom);
            }
        }
        out
    }
}
