//! `fidelity`: how close is RustyText to LibreOffice on a collection of documents?

use clap::{Parser, ValueEnum};
use rt_fidelity::baseline::Baseline;
use rt_fidelity::engine::{Engine, LibreOffice, RustyText};
use rt_fidelity::report::{Summary, summarize, write_html};
use rt_fidelity::run::{Setup, run};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Clone, Copy, ValueEnum)]
enum Tested {
    Rustytext,
    /// LibreOffice against itself, to check the tool.
    Libreoffice,
}

/// Compares RustyText with LibreOffice and writes notes out of 100.
#[derive(Parser)]
struct Options {
    /// Folder of documents.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus"))]
    corpus: PathBuf,
    /// Folder for references and intermediate files.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/fidelity"))]
    work: PathBuf,
    /// Folder of the report [default: WORK/report-MODE].
    #[arg(long)]
    out: Option<PathBuf>,
    #[arg(long, value_enum, default_value = "rustytext")]
    engine: Tested,
    /// Give the engine these files instead, under the same names (degraded copies).
    #[arg(long)]
    candidates: Option<PathBuf>,
    /// Open, save, and compare what LibreOffice shows of the saved file.
    #[arg(long)]
    roundtrip: bool,
    /// Only documents whose name contains this; may be repeated.
    #[arg(long)]
    filter: Vec<String>,
    /// Accepted notes [default: CORPUS/scores.json].
    #[arg(long)]
    baseline: Option<PathBuf>,
    /// Fail (code 1) if a note fell by more than 1 point below the baseline.
    #[arg(long, conflicts_with = "update_baseline")]
    check: bool,
    /// Accept the notes of this run.
    #[arg(long)]
    update_baseline: bool,
}

fn main() -> ExitCode {
    match measure(&Options::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("fidelity: {e}");
            ExitCode::from(2)
        }
    }
}

fn measure(options: &Options) -> Result<bool, String> {
    let missing = "LibreOffice not found: set SOFFICE to its `soffice` program";
    let mut office = LibreOffice::find().ok_or(missing)?;
    let mut engine: Box<dyn Engine> = match options.engine {
        Tested::Rustytext => Box::new(RustyText::default()),
        Tested::Libreoffice => Box::new(LibreOffice::find().ok_or(missing)?),
    };
    let setup = Setup {
        corpus: options.corpus.clone(),
        candidates: options.candidates.clone(),
        work: options.work.clone(),
        roundtrip: options.roundtrip,
        filters: options.filter.clone(),
    };
    let version = office.version()?;
    let measured = run(&setup, &mut office, version, engine.as_mut())?;
    let summary = summarize(engine.name(), setup.mode(), &measured);
    let out = options.out.clone().unwrap_or_else(|| options.work.join(format!("report-{}", setup.mode())));
    fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    write_html(&out, &summary, &measured)?;
    let json = serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?;
    fs::write(out.join("results.json"), json + "\n").map_err(|e| format!("cannot write results.json: {e}"))?;
    print(&summary, &out);
    accept(options, &summary)
}

fn print(summary: &Summary, out: &Path) {
    let mut worst: Vec<_> = summary.documents.iter().collect();
    worst.sort_by(|a, b| a.1.score.total_cmp(&b.1.score));
    for (name, s) in worst.iter().take(10) {
        let why = s.error.as_deref().unwrap_or("");
        println!("{:6.2}  {name}  {why}", s.score);
    }
    for (topic, note) in &summary.topics {
        println!("{note:6.2}  [{topic}]");
    }
    println!("mean {:.2} over {} documents; report: {}", summary.mean, summary.documents.len(), out.join("index.html").display());
}

fn accept(options: &Options, summary: &Summary) -> Result<bool, String> {
    if !options.check && !options.update_baseline {
        return Ok(true);
    }
    let path = options.baseline.clone().unwrap_or_else(|| options.corpus.join("scores.json"));
    let mut baseline = Baseline::load(&path)?;
    let partial = !options.filter.is_empty();
    if options.update_baseline {
        baseline.update(summary, partial);
        baseline.save(&path)?;
        return Ok(true);
    }
    let problems = baseline.regressions(summary, partial);
    for problem in &problems {
        eprintln!("regression: {problem}");
    }
    Ok(problems.is_empty())
}
