//! The notes accepted so far: a later run must not fall below them.

use crate::report::Summary;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Largest loss of a document that is not a failure.
pub const TOLERANCE: f64 = 1.0;

/// Notes of each document, for each mode.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Baseline {
    pub modes: BTreeMap<String, BTreeMap<String, f64>>,
}

impl Baseline {
    /// An absent file is an empty baseline.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Takes the notes of a run; a partial run keeps the others.
    pub fn update(&mut self, summary: &Summary, partial: bool) {
        let notes = self.modes.entry(summary.mode.clone()).or_default();
        if !partial {
            notes.clear();
        }
        notes.extend(summary.documents.iter().map(|(name, s)| (name.clone(), s.score)));
    }

    /// What got worse, one line each. A partial run does not miss the documents it left out.
    pub fn regressions(&self, summary: &Summary, partial: bool) -> Vec<String> {
        let empty = BTreeMap::new();
        let notes = self.modes.get(&summary.mode).unwrap_or(&empty);
        let mut problems = Vec::new();
        for (name, &before) in notes {
            match summary.documents.get(name) {
                Some(now) if now.score < before - TOLERANCE => {
                    problems.push(format!("{name} ({}): {before:.2} -> {:.2}", summary.mode, now.score));
                }
                None if !partial => problems.push(format!("{name} ({}): no longer measured", summary.mode)),
                _ => {}
            }
        }
        let unknown = summary.documents.keys().filter(|name| !notes.contains_key(*name));
        problems.extend(unknown.map(|name| format!("{name} ({}): not in the baseline, update it", summary.mode)));
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::score::Score;

    fn summary(notes: &[(&str, f64)]) -> Summary {
        Summary {
            engine: "x".into(),
            mode: "render".into(),
            mean: 0.0,
            topics: BTreeMap::new(),
            documents: notes.iter().map(|&(n, s)| (n.to_owned(), Score { score: s, ..Score::default() })).collect(),
        }
    }

    #[test]
    fn a_drop_of_more_than_one_point_fails() {
        let mut baseline = Baseline::default();
        baseline.update(&summary(&[("a", 80.0), ("b", 50.0)]), false);
        assert!(baseline.regressions(&summary(&[("a", 79.0), ("b", 90.0)]), false).is_empty());
        assert_eq!(baseline.regressions(&summary(&[("a", 78.9), ("b", 50.0)]), false).len(), 1);
        assert_eq!(baseline.regressions(&summary(&[("a", 80.0)]), false).len(), 1);
        assert!(baseline.regressions(&summary(&[("a", 80.0)]), true).is_empty());
        assert_eq!(baseline.regressions(&summary(&[("a", 80.0), ("b", 50.0), ("c", 1.0)]), false).len(), 1);
    }
}
