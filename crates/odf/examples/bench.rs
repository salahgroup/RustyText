//! Times the reading and writing of one file: best and median of several runs.

use rt_core::Result;
use std::time::Instant;

fn main() -> Result<()> {
    let Some(path) = std::env::args().nth(1) else { return Ok(()) };
    let bytes = std::fs::read(path)?;
    let (mut reads, mut writes) = (Vec::new(), Vec::new());
    for _ in 0..21 {
        let started = Instant::now();
        let doc = rt_odf::read(&bytes)?;
        reads.push(started.elapsed().as_secs_f64() * 1000.0);
        let started = Instant::now();
        rt_odf::write(&doc)?;
        writes.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    for (name, mut times) in [("read", reads), ("write", writes)] {
        times.sort_by(f64::total_cmp);
        let at = |i: usize| times.get(i).copied().unwrap_or(0.0);
        println!("{name}: best {:.0} ms, median {:.0} ms", at(0), at(times.len() / 2));
    }
    Ok(())
}
