//! The results as JSON, to follow progress, and as pages of pictures, to see what is wrong.

mod html;

pub use html::write_html;

use crate::run::Measured;
use crate::score::Score;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Everything measured in one run. No date: two identical runs give identical files.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Summary {
    pub engine: String,
    /// `render` or `roundtrip`.
    pub mode: String,
    pub mean: f64,
    /// Mean note of each folder of the collection.
    pub topics: BTreeMap<String, f64>,
    pub documents: BTreeMap<String, Score>,
}

fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    (values.iter().sum::<f64>() / values.len() as f64 * 100.0).round() / 100.0
}

pub fn summarize(engine: &str, mode: &str, measured: &[Measured]) -> Summary {
    let mut topics: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for m in measured {
        topics.entry(m.entry.topic.clone()).or_default().push(m.score.score);
    }
    Summary {
        engine: engine.into(),
        mode: mode.into(),
        mean: mean(&measured.iter().map(|m| m.score.score).collect::<Vec<_>>()),
        topics: topics.into_iter().map(|(topic, notes)| (topic, mean(&notes))).collect(),
        documents: measured.iter().map(|m| (m.entry.name.clone(), m.score.clone())).collect(),
    }
}
