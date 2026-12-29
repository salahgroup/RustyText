//! Reading, writing and reading again gives the same document, on files LibreOffice wrote.

mod common;

use common::{difference, portrait};

#[test]
fn every_sample_survives_a_round_trip() {
    let folder = std::env::var("ODF_SAMPLES").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data").into());
    let mut failures = Vec::new();
    let mut seen = 0;
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|e| e == "odt" || e == "fodt" || e == "ott") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let first = match rt_odf::read(&bytes) {
            Err(rt_core::Error::PasswordRequired) => continue,
            other => other,
        };
        seen += 1;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let result = first.and_then(|first| {
            for write in [rt_odf::write, rt_odf::write_flat] {
                let second = rt_odf::read(&write(&first)?)?;
                if let Some(d) = difference(&portrait(&first), &portrait(&second)) {
                    failures.push(format!("{name}: {d}"));
                    break;
                }
            }
            Ok(())
        });
        if let Err(e) = result {
            failures.push(format!("{name}: {e}"))
        }
    }
    assert!(seen > 0, "no sample found");
    assert!(failures.is_empty(), "{} of {seen} differ:\n{}", failures.len(), failures.join("\n\n"));
}
