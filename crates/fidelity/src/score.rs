//! One note out of 100 for a document.

use crate::compare::{InkCount, compare_words, ink_count};
use crate::extract::{Raster, Rendering, read_png};
use serde::{Deserialize, Serialize};

/// Weights of text, line breaks, word places and picture.
const WEIGHTS: [f64; 4] = [0.15, 0.20, 0.35, 0.30];

/// Lost text is a defect of its own, however long the document: one word costs 1.5 %, many cost 10 % at most.
const LOSS_PENALTY: f64 = 0.1;
const LOSS_DECAY: f64 = 0.85;

/// The note of a document and what it is made of. Shares go from 0 to 1; `None` when there is nothing to compare.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Score {
    pub score: f64,
    /// Page count of the reference, then of the candidate.
    pub pages: [usize; 2],
    pub text: Option<f64>,
    pub lines: Option<f64>,
    pub position: Option<f64>,
    pub image: Option<f64>,
    /// Why there is no rendering; the note is then 0.
    pub error: Option<String>,
}

impl Score {
    pub fn failed(reference_pages: usize, error: String) -> Self {
        Self { pages: [reference_pages, 0], error: Some(error), ..Self::default() }
    }
}

/// Compares two renderings of one document.
pub fn score(reference: &Rendering, candidate: &Rendering) -> Result<Score, String> {
    let words = compare_words(&reference.pages, &candidate.pages);
    let mut ink = InkCount::default();
    let blank = Raster::default();
    for page in 0..reference.pictures.len().max(candidate.pictures.len()) {
        let load = |side: &Rendering| side.pictures.get(page).map(|p| read_png(p)).transpose();
        let (a, b) = (load(reference)?, load(candidate)?);
        ink.add(ink_count(a.as_ref().unwrap_or(&blank), b.as_ref().unwrap_or(&blank)));
    }
    let pages = [reference.pages.len(), candidate.pages.len()];
    let shares = [words.map(|w| w.text), words.map(|w| w.lines), words.map(|w| w.position), ink.score()];
    let lost = words.map_or(0, |w| w.lost);
    Ok(Score {
        score: total(pages, shares, lost),
        pages,
        text: shares[0],
        lines: shares[1],
        position: shares[2],
        image: shares[3],
        error: None,
    })
}

/// Weighted mean of what can be compared, scaled down for differing page counts and for lost words.
fn total(pages: [usize; 2], shares: [Option<f64>; 4], lost: usize) -> f64 {
    let present = || shares.iter().zip(WEIGHTS).filter_map(|(s, w)| s.map(|s| (s, w)));
    let weight: f64 = present().map(|(_, w)| w).sum();
    let mean = if weight > 0.0 { present().map(|(s, w)| s * w).sum::<f64>() / weight } else { 1.0 };
    let [a, b] = pages;
    let ratio = if a == b { 1.0 } else { a.min(b) as f64 / a.max(b) as f64 };
    let loss = 1.0 - LOSS_PENALTY * (1.0 - LOSS_DECAY.powi(i32::try_from(lost).unwrap_or(i32::MAX)));
    // Rounded down: only an identical rendering reaches 100.
    (mean * ratio * loss * 10_000.0 + 1e-6).floor() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_identity_gives_one_hundred() {
        let all = [Some(1.0); 4];
        assert_eq!(total([2, 2], all, 0), 100.0);
        assert_eq!(total([1, 1], [None, None, None, Some(1.0)], 0), 100.0);
        assert!(total([2, 2], [Some(1.0), Some(1.0), Some(1.0), Some(0.999_999)], 0) < 100.0);
    }

    #[test]
    fn an_extra_page_and_an_empty_rendering_cost() {
        assert_eq!(total([3, 4], [Some(1.0); 4], 0), 75.0);
        assert_eq!(total([1, 0], [Some(1.0); 4], 0), 0.0);
        assert_eq!(total([1, 1], [Some(0.0); 4], 0), 0.0);
    }

    #[test]
    fn one_lost_word_costs_more_than_a_point() {
        assert_eq!(total([1, 1], [Some(1.0); 4], 1), 98.5);
        assert!(total([1, 1], [Some(1.0); 4], 10_000_000_000) >= 90.0);
    }
}
