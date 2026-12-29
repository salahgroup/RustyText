//! `speed file.docx`: processor time of reading and writing, which does not depend on the load of the machine.

use std::time::{Duration, Instant};

/// Time this thread has spent running, on Linux.
fn on_cpu() -> Option<Duration> {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    stat.split_whitespace().next()?.parse().ok().map(Duration::from_nanos)
}

fn measure<T>(label: &str, mut work: impl FnMut() -> T) {
    let (mut wall, mut cpu) = (Duration::MAX, Duration::MAX);
    for _ in 0..15 {
        let (start, before) = (Instant::now(), on_cpu());
        std::hint::black_box(work());
        wall = wall.min(start.elapsed());
        if let (Some(a), Some(b)) = (before, on_cpu()) {
            cpu = cpu.min(b.saturating_sub(a));
        }
    }
    println!("{label}: best of 15, {cpu:?} of processor, {wall:?} elapsed");
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: speed file.docx")?;
    let bytes = std::fs::read(path)?;
    let document = rt_docx::read(&bytes)?;
    measure("unzip", || rt_docx::opc::Package::open(&bytes));
    let package = rt_docx::opc::Package::open(&bytes)?;
    let main = package.parts.get("word/document.xml").ok_or("no main part")?;
    measure("parse the main XML", || rt_docx::xml::parse(main, "document"));
    measure("read", || rt_docx::read(&bytes));
    measure("write", || rt_docx::write(&document));
    Ok(())
}
