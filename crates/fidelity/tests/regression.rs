//! The whole collection, with RustyText under test: no note may fall by more than one point.
//! The notes of right-to-left `.odt` files after saving depend on the fonts installed (up to 27 points): the reference
//! keeps the lowest seen.
//! To accept new notes: `cargo run -p rt-fidelity -- --update-baseline` (and the same with `--roundtrip`).

use rt_fidelity::baseline::Baseline;
use rt_fidelity::engine::{LibreOffice, RustyText};
use rt_fidelity::report::summarize;
use rt_fidelity::run::{Setup, run};
use std::path::Path;

#[test]
fn no_note_falls_below_the_baseline() {
    let Some(mut office) = LibreOffice::find() else {
        eprintln!("SKIPPED: LibreOffice not found, set SOFFICE");
        return;
    };
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let corpus = workspace.join("tests/corpus");
    let baseline = Baseline::load(&corpus.join("scores.json")).unwrap_or_default();
    let version = office.version().unwrap_or_default();
    let mut problems = Vec::new();
    for roundtrip in [false, true] {
        let setup = Setup {
            corpus: corpus.clone(),
            candidates: None,
            work: workspace.join("target/fidelity/regression"),
            roundtrip,
            filters: Vec::new(),
        };
        match run(&setup, &mut office, version.clone(), &mut RustyText::default()) {
            Ok(measured) => {
                assert!(measured.len() >= 60);
                problems.extend(baseline.regressions(&summarize("rustytext", setup.mode(), &measured), false));
            }
            Err(e) => problems.push(e),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
