//! `roundtrip in.docx [out.docx]`: reads, rewrites, and reports what differs when read again.

use rt_document::Document;

fn canonical(document: &Document) -> String {
    let text = format!("{document:#?}");
    // Node identifiers change at every reading.
    let mut out = String::new();
    let mut skip = false;
    for line in text.lines() {
        if skip {
            skip = !line.trim_start().starts_with(')');
            continue;
        }
        if line.trim_end().ends_with("NodeId(") {
            skip = true;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let input = args.next().ok_or("usage: roundtrip in.docx [out.docx]")?;
    let bytes = std::fs::read(&input)?;
    let start = std::time::Instant::now();
    let (first, losses) = rt_docx::read_with_losses(&bytes)?;
    let read = start.elapsed();
    let written = rt_docx::write(&first)?;
    println!("read in {read:?}, {} bytes written, losses: {losses:?}", written.len());
    let second = rt_docx::read(&written)?;
    if let Some(path) = args.next() {
        std::fs::write(&path, &written)?;
        std::fs::write(format!("{path}.1.txt"), canonical(&first))?;
        std::fs::write(format!("{path}.2.txt"), canonical(&second))?;
    }
    println!("same after round trip: {}", canonical(&first) == canonical(&second));
    Ok(())
}
