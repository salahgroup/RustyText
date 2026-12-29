use serde::{Deserialize, Serialize};
use std::iter::Sum;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// Signed length in EMU: 914 400 per inch, 12 700 per point, 360 000 per centimetre.
/// Exact for points, twips, millimetres and inches, so both OpenDocument and OOXML round-trip.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize)]
pub struct Length(pub i64);

impl Length {
    pub const ZERO: Self = Self(0);
    pub const PER_POINT: i64 = 12_700;
    pub const PER_TWIP: i64 = 635;
    pub const PER_INCH: i64 = 914_400;
    pub const PER_CM: i64 = 360_000;

    pub fn pt(v: f64) -> Self {
        Self((v * Self::PER_POINT as f64).round() as i64)
    }
    pub fn cm(v: f64) -> Self {
        Self((v * Self::PER_CM as f64).round() as i64)
    }
    pub fn mm(v: f64) -> Self {
        Self((v * 36_000.0).round() as i64)
    }
    pub fn inches(v: f64) -> Self {
        Self((v * Self::PER_INCH as f64).round() as i64)
    }
    /// CSS pixel, 1/96 inch.
    pub fn px(v: f64) -> Self {
        Self((v * 9_525.0).round() as i64)
    }
    pub const fn twips(v: i64) -> Self {
        Self(v * Self::PER_TWIP)
    }

    pub fn to_pt(self) -> f64 {
        self.0 as f64 / Self::PER_POINT as f64
    }
    pub fn to_cm(self) -> f64 {
        self.0 as f64 / Self::PER_CM as f64
    }
    pub fn to_inches(self) -> f64 {
        self.0 as f64 / Self::PER_INCH as f64
    }
    pub fn to_px(self) -> f64 {
        self.0 as f64 / 9_525.0
    }
    pub fn to_twips(self) -> i64 {
        (self.0 as f64 / Self::PER_TWIP as f64).round() as i64
    }

    pub fn scale(self, factor: f64) -> Self {
        Self((self.0 as f64 * factor).round() as i64)
    }
    pub fn abs(self) -> Self {
        Self(self.0.abs())
    }
}

impl Add for Length {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0)
    }
}
impl Sub for Length {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0)
    }
}
impl Neg for Length {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}
impl Mul<i64> for Length {
    type Output = Self;
    fn mul(self, o: i64) -> Self {
        Self(self.0 * o)
    }
}
impl Div<i64> for Length {
    type Output = Self;
    fn div(self, o: i64) -> Self {
        Self(self.0 / o)
    }
}
impl AddAssign for Length {
    fn add_assign(&mut self, o: Self) {
        self.0 += o.0
    }
}
impl SubAssign for Length {
    fn sub_assign(&mut self, o: Self) {
        self.0 -= o.0
    }
}
impl Sum for Length {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self::ZERO, Add::add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_exact() {
        assert_eq!(Length::pt(72.0), Length::inches(1.0));
        assert_eq!(Length::twips(20), Length::pt(1.0));
        assert_eq!(Length::cm(2.54), Length::inches(1.0));
        assert_eq!(Length::px(96.0), Length::inches(1.0));
        assert_eq!(Length::twips(1417).to_twips(), 1417);
    }
}
