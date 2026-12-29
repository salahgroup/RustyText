//! Measures a collection: reference by LibreOffice, candidate by the engine under test.

use crate::corpus::{self, Entry};
use crate::engine::{Engine, Job};
use crate::extract::{self, Rendering};
use crate::reference::Cache;
use crate::score::{Score, score};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// What to measure and where to keep the intermediate files.
#[derive(Clone, Debug)]
pub struct Setup {
    pub corpus: PathBuf,
    /// Other collection with the same names given to the engine, for degraded copies.
    pub candidates: Option<PathBuf>,
    pub work: PathBuf,
    /// Measure what LibreOffice shows of the file the engine saved.
    pub roundtrip: bool,
    /// Only the documents whose name contains one of these; all when empty.
    pub filters: Vec<String>,
}

impl Setup {
    pub fn mode(&self) -> &'static str {
        if self.roundtrip { "roundtrip" } else { "render" }
    }
}

/// A measured document, with what is needed to show it.
#[derive(Clone, Debug)]
pub struct Measured {
    pub entry: Entry,
    pub score: Score,
    pub reference: Rendering,
    pub candidate: Rendering,
}

/// Measures every document. `office` is LibreOffice, which makes the references; `engine` is under test.
pub fn run(setup: &Setup, office: &mut dyn Engine, version: String, engine: &mut dyn Engine) -> Result<Vec<Measured>, String> {
    let mut entries = corpus::discover(&setup.corpus)?;
    if !setup.filters.is_empty() {
        entries.retain(|e| setup.filters.iter().any(|f| e.name.contains(f.as_str())));
    }
    if entries.is_empty() {
        return Err(format!("no document to measure in {}", setup.corpus.display()));
    }
    let cache = Cache::new(setup.work.join("ref"), version);
    let inputs: Vec<PathBuf> = entries.iter().map(|e| e.path.clone()).collect();
    let references = cache.renderings(office, &inputs);
    let candidates = candidates(setup, &entries, office, engine)?;
    let pending: Vec<_> = entries.into_iter().zip(references).zip(candidates).collect();
    parallel(pending, |((entry, reference), candidate)| {
        // Without reference there is nothing to judge: that is a failure of the tool, not a note of 0.
        let reference = reference.map_err(|e| format!("no reference for {}: {e}", entry.name))?;
        let (score, candidate) = match candidate {
            Ok(candidate) => (score(&reference, &candidate)?, candidate),
            Err(e) => (Score::failed(reference.pages.len(), e), Rendering::default()),
        };
        Ok(Measured { entry, score, reference, candidate })
    })
}

/// Threads used to compare: the machine may be shared.
const THREADS: usize = 3;

/// Applies `work` to every item on a few threads, keeping the order.
pub(crate) fn parallel<T: Send, R: Send>(items: Vec<T>, work: impl Fn(T) -> Result<R, String> + Sync) -> Result<Vec<R>, String> {
    let count = items.len();
    let queue = Mutex::new(items.into_iter().enumerate());
    let done = Mutex::new(Vec::with_capacity(count));
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().unwrap_or_else(PoisonError::into_inner).next();
                    let Some((index, item)) = next else { break };
                    let result = work(item);
                    done.lock().unwrap_or_else(PoisonError::into_inner).push((index, result));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}

fn candidates(
    setup: &Setup,
    entries: &[Entry],
    office: &mut dyn Engine,
    engine: &mut dyn Engine,
) -> Result<Vec<Result<Rendering, String>>, String> {
    let root = setup.work.join("candidate").join(format!("{}-{}", engine.name(), setup.mode()));
    if root.exists() {
        fs::remove_dir_all(&root).map_err(|e| format!("cannot clear {}: {e}", root.display()))?;
    }
    let from = setup.candidates.as_deref().unwrap_or(&setup.corpus);
    let dirs: Vec<PathBuf> = entries.iter().map(|e| root.join(e.name.replace('/', "__"))).collect();
    for dir in &dirs {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let jobs = |output: &dyn Fn(&Entry) -> String, input: &dyn Fn(&Entry, &Path) -> PathBuf| -> Vec<Job> {
        entries.iter().zip(&dirs).map(|(e, dir)| Job { input: input(e, dir), output: dir.join(output(e)) }).collect()
    };
    let results = if setup.roundtrip {
        let saved = |e: &Entry| format!("saved.{}", e.path.extension().and_then(|x| x.to_str()).unwrap_or("odt"));
        let saving = engine.resave(&jobs(&saved, &|e, _| from.join(&e.name)));
        let rendering = office.export_pdf(&jobs(&|_| "document.pdf".into(), &|e, dir| dir.join(saved(e))));
        saving.into_iter().zip(rendering).map(|(saving, rendering)| saving.and(rendering)).collect()
    } else {
        engine.export_pdf(&jobs(&|_| "document.pdf".into(), &|e, _| from.join(&e.name)))
    };
    parallel(results.into_iter().zip(&dirs).collect(), |(result, dir)| {
        Ok(result.and_then(|()| extract::extract(&dir.join("document.pdf"), dir)).and_then(|()| extract::load(dir)))
    })
}
