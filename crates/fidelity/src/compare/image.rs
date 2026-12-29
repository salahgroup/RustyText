use crate::extract::Raster;

/// A channel this far from white is ink.
const INK: u8 = 16;
/// Largest channel difference between two pixels counted as alike: absorbs smoothing.
const ALIKE: u8 = 48;

/// Ink pixels of two pictures, and how many of them have a counterpart within one pixel.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct InkCount {
    pub ink: u64,
    pub matched: u64,
}

impl InkCount {
    pub fn add(&mut self, other: Self) {
        self.ink += other.ink;
        self.matched += other.matched;
    }

    /// Share of matched ink, `None` when both sides are blank.
    pub fn score(self) -> Option<f64> {
        (self.ink > 0).then_some(self.matched as f64 / self.ink as f64)
    }
}

fn is_ink(p: [u8; 3]) -> bool {
    p.iter().any(|&c| 255 - c > INK)
}

fn found_near(picture: &Raster, x: usize, y: usize, colour: [u8; 3]) -> bool {
    let alike = |p: [u8; 3]| p.iter().zip(colour).all(|(&a, b)| a.abs_diff(b) <= ALIKE);
    (y.saturating_sub(1)..=y + 1).any(|ny| (x.saturating_sub(1)..=x + 1).any(|nx| picture.get(nx, ny).is_some_and(alike)))
}

/// Pixels looked at together: a blank stretch is skipped with one memory comparison.
const STRETCH: usize = 32;
const BLANK: [[u8; 3]; STRETCH] = [[255; 3]; STRETCH];

/// Calls `visit` for every ink pixel.
fn for_each_ink(picture: &Raster, mut visit: impl FnMut(usize, usize, [u8; 3])) {
    for (y, row) in picture.pixels.chunks(picture.width.max(1)).enumerate() {
        for (number, stretch) in row.chunks(STRETCH).enumerate() {
            if BLANK.get(..stretch.len()).is_some_and(|blank| blank == stretch) {
                continue;
            }
            for (x, &colour) in stretch.iter().enumerate() {
                if is_ink(colour) {
                    visit(number * STRETCH + x, y, colour);
                }
            }
        }
    }
}

/// Ink of `from` and how much of it `other` has too.
fn one_way(from: &Raster, other: &Raster) -> InkCount {
    let mut count = InkCount::default();
    for_each_ink(from, |x, y, colour| {
        count.ink += 1;
        // The same pixel first: by far the most common case.
        count.matched += u64::from(other.get(x, y) == Some(colour) || found_near(other, x, y, colour));
    });
    count
}

/// Counts both ways, so that ink missing and ink in excess both cost. A missing page is an empty picture.
pub fn ink_count(reference: &Raster, candidate: &Raster) -> InkCount {
    let mut count = one_way(reference, candidate);
    count.add(one_way(candidate, reference));
    count
}

/// The reference in pale grey; red where only it has ink, blue where only the candidate has.
pub fn difference(reference: &Raster, candidate: &Raster) -> Raster {
    let width = reference.width.max(candidate.width);
    let height = reference.height.max(candidate.height);
    let mut out = Raster::filled(width, height, [255; 3]);
    for_each_ink(candidate, |x, y, colour| {
        if !found_near(reference, x, y, colour) {
            out.set(x, y, [0, 60, 230]);
        }
    });
    for_each_ink(reference, |x, y, colour| {
        out.set(x, y, if found_near(candidate, x, y, colour) { [190; 3] } else { [220, 0, 0] });
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Black vertical strokes one pixel wide, every eight pixels, moved by `shift`.
    fn strokes(shift: usize) -> Raster {
        let mut picture = Raster::filled(80, 20, [255; 3]);
        for x in (8..72).step_by(8) {
            for y in 4..16 {
                picture.set(x + shift, y, [0; 3]);
            }
        }
        picture
    }

    #[test]
    fn one_pixel_is_tolerated_and_two_points_are_not() {
        assert_eq!(ink_count(&strokes(0), &strokes(0)).score(), Some(1.0));
        assert_eq!(ink_count(&strokes(0), &strokes(1)).score(), Some(1.0));
        // 2 points are 2.7 pixels at 96 dpi.
        assert_eq!(ink_count(&strokes(0), &strokes(3)).score(), Some(0.0));
    }

    #[test]
    fn a_blank_or_missing_page_matches_nothing() {
        let blank = Raster::filled(80, 20, [255; 3]);
        assert_eq!(ink_count(&strokes(0), &blank).score(), Some(0.0));
        assert_eq!(ink_count(&strokes(0), &Raster::default()).score(), Some(0.0));
        assert_eq!(ink_count(&blank, &blank).score(), None);
    }

    #[test]
    fn another_colour_is_seen() {
        let mut red = strokes(0);
        red.pixels.iter_mut().filter(|p| **p == [0; 3]).for_each(|p| *p = [200, 0, 0]);
        assert_eq!(ink_count(&strokes(0), &red).score(), Some(0.0));
        let diff = difference(&strokes(0), &red);
        assert!(diff.pixels.contains(&[220, 0, 0]) || diff.pixels.contains(&[0, 60, 230]));
    }
}
