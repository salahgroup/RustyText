//! References made by LibreOffice, kept until the document, the program or the settings change.

use crate::engine::{Engine, Job};
use crate::extract::{self, Rendering};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

/// Raise when the way references are made changes.
const FORMAT: u32 = 1;

/// Directory of renderings, one sub-directory per content.
pub struct Cache {
    root: PathBuf,
    version: String,
}

impl Cache {
    pub fn new(root: PathBuf, version: String) -> Self {
        Self { root, version }
    }

    fn slot(&self, input: &Path) -> Result<PathBuf, String> {
        let bytes = fs::read(input).map_err(|e| format!("cannot read {}: {e}", input.display()))?;
        let mut hash = Sha256::new();
        hash.update(format!("{FORMAT}\n{}\n{}\n{:?}\n", self.version, extract::DPI, input.extension()));
        hash.update(&bytes);
        Ok(self.root.join(hash.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect::<String>()))
    }

    /// The rendering of each input, asking `engine` only for those not kept yet.
    pub fn renderings(&self, engine: &mut dyn Engine, inputs: &[PathBuf]) -> Vec<Result<Rendering, String>> {
        let slots: Vec<Result<PathBuf, String>> = inputs.iter().map(|input| self.slot(input)).collect();
        let mut jobs: Vec<Job> = Vec::new();
        for (input, slot) in inputs.iter().zip(&slots) {
            let Ok(slot) = slot else { continue };
            let output = slot.join("document.pdf");
            if !slot.join("done").is_file() && !jobs.iter().any(|j| j.output == output) {
                // Leftovers of an interrupted run; absent most of the time.
                let _ = fs::remove_dir_all(slot);
                if fs::create_dir_all(slot).is_ok() {
                    jobs.push(Job { input: input.clone(), output });
                }
            }
        }
        let results = if jobs.is_empty() { Vec::new() } else { engine.export_pdf(&jobs) };
        let mut failures: Vec<(PathBuf, String)> = Vec::new();
        for (job, result) in jobs.iter().zip(results) {
            let dir = job.output.parent().unwrap_or(&self.root);
            let made = result
                .and_then(|()| extract::extract(&job.output, dir))
                .and_then(|()| fs::write(dir.join("done"), b"").map_err(|e| e.to_string()));
            if let Err(e) = made {
                failures.push((dir.to_owned(), e));
            }
        }
        slots
            .into_iter()
            .map(|slot| {
                let slot = slot?;
                match failures.iter().find(|(dir, _)| *dir == slot) {
                    Some((_, e)) => Err(e.clone()),
                    None => extract::load(&slot),
                }
            })
            .collect()
    }
}
