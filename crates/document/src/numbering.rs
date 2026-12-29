use crate::{CharProps, ParaProps};
use rt_core::Length;
use serde::{Deserialize, Serialize};

/// 0 is reserved for "no list".
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct ListId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ListRef {
    pub list: ListId,
    /// 0 to 8.
    pub level: u8,
    /// Starts the count again at this value from this paragraph on.
    pub restart: Option<u32>,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ListDef {
    pub name: Option<String>,
    /** Nine levels at most. */
    pub levels: Vec<ListLevel>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ListLevel {
    pub marker: Marker,
    pub start: u32,
    pub char: CharProps,
    /// Indents of the level: `indent_first` is negative for a hanging number.
    pub para: ParaProps,
    /// Gap after the marker when no tab applies.
    pub gap: Length,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Marker {
    None,
    Bullet(String),
    /// `template` holds the text around the numbers, with `%1` to `%9` for each level: `%1.%2)`.
    Number {
        format: NumberFormat,
        template: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum NumberFormat {
    Decimal,
    DecimalZero,
    UpperRoman,
    LowerRoman,
    UpperLetter,
    LowerLetter,
    Ordinal,
    None,
}

impl NumberFormat {
    pub fn write(self, n: u32) -> String {
        let letters = |first: u8| match n {
            0 => "0".into(),
            _ => char::from(first + ((n - 1) % 26) as u8).to_string().repeat(((n - 1) / 26 + 1).min(50) as usize),
        };
        match self {
            Self::Decimal => n.to_string(),
            Self::DecimalZero => format!("{n:02}"),
            Self::UpperRoman => roman(n),
            Self::LowerRoman => roman(n).to_lowercase(),
            Self::UpperLetter => letters(b'A'),
            Self::LowerLetter => letters(b'a'),
            Self::Ordinal => format!("{n}."),
            Self::None => String::new(),
        }
    }
}

fn roman(mut n: u32) -> String {
    if n == 0 || n >= 4000 {
        return n.to_string();
    }
    let mut out = String::new();
    for (value, text) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= value {
            out.push_str(text);
            n -= value
        }
    }
    out
}

impl ListDef {
    fn build(marker: impl Fn(u8) -> Marker) -> Self {
        let level = |i: u8| ListLevel {
            marker: marker(i),
            start: 1,
            char: CharProps::default(),
            gap: Length::ZERO,
            para: ParaProps {
                indent_start: Some(Length::cm(0.635) * (i64::from(i) + 2)),
                indent_first: Some(Length::cm(-0.635)),
                ..ParaProps::default()
            },
        };
        Self { name: None, levels: (0..9).map(level).collect() }
    }

    pub fn bullets() -> Self {
        Self::build(|i| Marker::Bullet(["•", "◦", "▪"][usize::from(i % 3)].into()))
    }

    pub fn numbers() -> Self {
        Self::build(|i| Marker::Number {
            format: [NumberFormat::Decimal, NumberFormat::LowerLetter, NumberFormat::LowerRoman][usize::from(i % 3)],
            template: format!("%{}.", i + 1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written() {
        assert_eq!([4, 1994].map(|n| NumberFormat::UpperRoman.write(n)), ["IV", "MCMXCIV"]);
        assert_eq!([1, 26, 27, 53].map(|n| NumberFormat::LowerLetter.write(n)), ["a", "z", "aa", "aaa"]);
        assert_eq!(ListDef::numbers().levels.len(), 9);
    }
}
