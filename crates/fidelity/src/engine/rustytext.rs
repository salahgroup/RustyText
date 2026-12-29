use super::{Engine, Job};
use rt_document::Document;
use rt_files::Format;
use rt_fonts::FontStore;
use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

/// Largest input read; the corpus is made of small files.
const MAX_INPUT: u64 = 64 << 20;

/// The office under test, called in this process.
pub struct RustyText {
    /// Time allowed for one document.
    pub timeout: Duration,
}

impl Default for RustyText {
    fn default() -> Self {
        Self { timeout: Duration::from_secs(60) }
    }
}

impl Engine for RustyText {
    fn name(&self) -> &'static str {
        "rustytext"
    }

    fn export_pdf(&mut self, jobs: &[Job]) -> Vec<Result<(), String>> {
        jobs.iter().map(|job| guarded(self.timeout, job.clone(), export)).collect()
    }

    fn resave(&mut self, jobs: &[Job]) -> Vec<Result<(), String>> {
        jobs.iter().map(|job| guarded(self.timeout, job.clone(), resave)).collect()
    }
}

/// A panic or an endless loop in the office must cost one document, not the whole measure.
fn guarded(timeout: Duration, job: Job, work: fn(&Job) -> Result<(), String>) -> Result<(), String> {
    let (send, receive) = mpsc::channel();
    let worker = std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
        // The receiver is gone only after a timeout.
        let _ = send.send(work(&job));
    });
    worker.map_err(|e| e.to_string())?;
    match receive.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(format!("RustyText did not finish within {} s", timeout.as_secs())),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err("RustyText panicked".into()),
    }
}

fn open(path: &Path) -> Result<(Document, Format), String> {
    let size = fs::metadata(path).map_err(|e| format!("cannot read: {e}"))?.len();
    if size > MAX_INPUT {
        return Err(format!("file refused: {size} bytes"));
    }
    let bytes = fs::read(path).map_err(|e| format!("cannot read: {e}"))?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    rt_files::open(&bytes, name).map_err(|e| format!("open: {e}"))
}

fn export(job: &Job) -> Result<(), String> {
    let (document, _) = open(&job.input)?;
    // Bundled fonts only: LibreOffice ships the same ones, and the measure must not depend on the machine.
    let mut engine = rt_layout::Engine::new(FontStore::bundled());
    engine.options.file_name = job.input.file_name().map(|n| n.to_string_lossy().into_owned());
    engine.options.printing = true;
    engine.set_hyphenator(Some(std::sync::Arc::new(rt_language::hyphenate)));
    let layout = engine.layout(&document);
    if layout.pages.is_empty() {
        return Err("layout produced no page".into());
    }
    let options = rt_pdf::PdfOptions::default();
    let pdf = rt_pdf::write(&layout.pages, &document.media, &engine.fonts, &document.meta, &options).map_err(|e| format!("PDF: {e}"))?;
    fs::write(&job.output, pdf).map_err(|e| format!("cannot write: {e}"))
}

fn resave(job: &Job) -> Result<(), String> {
    let (document, format) = open(&job.input)?;
    let bytes = rt_files::save(&document, format).map_err(|e| format!("save: {e}"))?;
    fs::write(&job.output, bytes).map_err(|e| format!("cannot write: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        Job { input: "in".into(), output: "out".into() }
    }

    #[test]
    #[allow(clippy::panic)]
    fn a_crash_or_a_hang_is_an_error() {
        let long = Duration::from_secs(5);
        assert_eq!(guarded(long, job(), |_| panic!("boom")), Err("RustyText panicked".into()));
        let hang = |_: &Job| {
            std::thread::sleep(Duration::from_secs(30));
            Ok(())
        };
        assert!(guarded(Duration::from_millis(50), job(), hang).is_err_and(|e| e.contains("did not finish")));
        assert_eq!(guarded(long, job(), |_| Ok(())), Ok(()));
    }
}
