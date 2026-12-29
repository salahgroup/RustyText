//! Helpers shared by the integration tests.

use rt_document::Document;

/// The document as text, without the identifiers that differ between two readings.
pub fn portrait(doc: &Document) -> String {
    // Media bytes would drown everything else: keep their length and a checksum.
    let mut doc = doc.clone();
    for media in doc.media.values_mut() {
        let sum: u64 = media.bytes.iter().map(|b| u64::from(*b)).sum();
        let short = format!("{} {sum}", media.bytes.len()).into_bytes();
        std::sync::Arc::make_mut(media).bytes = short;
    }
    let text = format!("{doc:#?}");
    let mut out = String::with_capacity(text.len());
    let mut id = false;
    for line in text.lines() {
        if !id && !line.contains("NodeId(") {
            // Layout notes are keyed by identifiers too: only their values are compared.
            match ["rt:table-space:", "rt:header-gap:", "rt:first-page:", "rt:inline-shift:"]
                .iter()
                .find_map(|k| Some((*k, line.split_once(k)?)))
            {
                Some((key, (before, after))) => out.extend([before, key, after.trim_start_matches(|c: char| c.is_ascii_digit())]),
                None => out.push_str(line),
            }
            out.push('\n');
        }
        id = line.trim_end().ends_with("NodeId(") || (id && !line.trim_start().starts_with(')'));
    }
    out
}

/// First lines that differ, with what surrounds them.
pub fn difference(a: &str, b: &str) -> Option<String> {
    if a == b {
        return None;
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let at = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    let show = |v: &[&str]| v.iter().skip(at.saturating_sub(12)).take(20).copied().collect::<Vec<_>>().join("\n");
    Some(format!("line {at}\n--- first\n{}\n--- second\n{}", show(&a), show(&b)))
}
