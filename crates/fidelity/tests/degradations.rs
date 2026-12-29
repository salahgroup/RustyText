//! The tool itself, checked with LibreOffice as the office under test: 100 against itself, less once degraded.

use rt_fidelity::engine::LibreOffice;
use rt_fidelity::run::{Measured, Setup, run};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A sample of different natures: running text, table, pictures, several pages, explicit fonts, a long document.
const SAMPLE: [&str; 6] = ["align-justify.", "table-simple.", "images-inline.", "header-footer.", "fonts-families.", "thesis."];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn measure(work: &Path, candidates: Option<PathBuf>, names: &[&str], roundtrip: bool) -> Vec<Measured> {
    let (Some(mut office), Some(mut engine)) = (LibreOffice::find(), LibreOffice::find()) else { return Vec::new() };
    let setup = Setup {
        corpus: workspace().join("tests/corpus"),
        candidates,
        work: work.to_owned(),
        roundtrip,
        filters: names.iter().map(|&n| n.to_owned()).collect(),
    };
    let version = office.version().unwrap_or_default();
    run(&setup, &mut office, version, &mut engine).unwrap_or_default()
}

fn degraded(kind: &str, into: &Path, names: &[&str]) -> bool {
    let mut command = Command::new("python3");
    command.arg(workspace().join("tests/corpus/generate/generate.py")).args(["--degrade", kind, "--out"]).arg(into);
    for name in names {
        command.args(["--only", name.trim_end_matches('.')]);
    }
    command.output().is_ok_and(|o| o.status.success())
}

#[test]
fn libreoffice_scores_100_and_every_defect_lowers_the_note() {
    if LibreOffice::find().is_none() {
        eprintln!("SKIPPED: LibreOffice not found, set SOFFICE");
        return;
    }
    let work = workspace().join("target/fidelity/self-test");
    let same = measure(&work, None, &SAMPLE, false);
    assert_eq!(same.len(), 2 * SAMPLE.len());
    for m in &same {
        assert_eq!(m.score.score, 100.0, "{}: {:?}", m.entry.name, m.score);
    }
    for kind in ["shift", "font", "word", "page"] {
        let dir = work.join("degraded").join(kind);
        assert!(degraded(kind, &dir, &SAMPLE), "cannot write the {kind} copies");
        let measured = measure(&work, Some(dir), &SAMPLE, false);
        assert_eq!(measured.len(), 2 * SAMPLE.len());
        for m in measured {
            // More than the tolerance of the baseline, or the gate would let the defect through.
            assert!(m.score.score < 99.0, "{kind} went unnoticed on {}: {:?}", m.entry.name, m.score);
        }
    }
}

#[test]
fn a_round_trip_through_libreoffice_is_measured() {
    if LibreOffice::find().is_none() {
        eprintln!("SKIPPED: LibreOffice not found, set SOFFICE");
        return;
    }
    let measured = measure(&workspace().join("target/fidelity/self-test-roundtrip"), None, &["table-simple."], true);
    assert_eq!(measured.len(), 2);
    for m in measured {
        assert!(m.score.score > 90.0, "{}: {:?}", m.entry.name, m.score);
    }
}
