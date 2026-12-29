//! The measures, each from 0 (nothing alike) to 1 (identical).

mod image;
mod text;

pub use image::{InkCount, difference, ink_count};
pub use text::{TextMeasure, compare_words};
