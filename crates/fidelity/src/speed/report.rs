//! Medians of the runs, as a table and as JSON.

use super::process::Cost;
use serde::Serialize;
use std::fmt::Write as _;

/// One cell of the comparison; a `None` cost means the program failed.
#[derive(Serialize, Default, Debug)]
pub struct Row {
    pub document: String,
    pub input: String,
    pub output: String,
    /// Pages of the PDF each program wrote; `None` for other outputs.
    pub pages: Option<(u32, u32)>,
    pub rustytext: Option<Cost>,
    pub libreoffice: Option<Cost>,
    pub server: Option<Cost>,
    pub errors: Vec<String>,
}

/// Median of each measure on its own.
pub fn median(runs: &[Cost]) -> Option<Cost> {
    let middle = |values: &mut Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values.get(values.len() / 2).copied()
    };
    Some(Cost {
        wall: middle(&mut runs.iter().map(|c| c.wall).collect())?,
        cpu: middle(&mut runs.iter().map(|c| c.cpu).collect())?,
        pss: middle(&mut runs.iter().map(|c| c.pss as f64).collect())? as u64,
    })
}

/// Cases where RustyText is not faster than the running LibreOffice, or uses more than half of its memory.
pub fn misses(rows: &[Row]) -> (Vec<String>, Vec<String>) {
    let (mut slow, mut heavy) = (Vec::new(), Vec::new());
    for row in rows {
        let Some(ours) = row.rustytext else {
            slow.push(format!("{} {}>{}: failed", row.document, row.input, row.output));
            continue;
        };
        // Opening has no running equivalent of the cold start, and the reverse.
        let Some(theirs) = row.server.or(row.libreoffice) else { continue };
        let name = format!("{} {}>{}", row.document, row.input, row.output);
        if ours.wall >= theirs.wall {
            slow.push(format!("{name}: {:.3} s against {:.3} s", ours.wall, theirs.wall));
        }
        if ours.pss * 2 > theirs.pss {
            heavy.push(format!("{name}: {} MB against {} MB", ours.pss / 1_000_000, theirs.pss / 1_000_000));
        }
    }
    (slow, heavy)
}

fn cell(cost: Option<Cost>) -> String {
    cost.map_or_else(|| format!("{:>24}", "-"), |c| format!("{:8.3} {:7.2} {:7.0}", c.wall, c.cpu, c.pss as f64 / 1e6))
}

pub fn table(rows: &[Row]) -> String {
    let mut out = format!(
        "{:<28} {:>11} | {:^24} | {:^24} | {:^24}\n{:<40} | {h} | {h} | {h}\n",
        "case",
        "pages",
        "RustyText",
        "LibreOffice started",
        "LibreOffice running",
        "",
        h = "  wall s   cpu s  Pss MB"
    );
    for row in rows {
        let name = format!("{} {}>{}", row.document, row.input, row.output);
        let pages = row.pages.map_or(String::new(), |(a, b)| format!("{a}/{b}"));
        let _ = writeln!(out, "{name:<28} {pages:>11} | {} | {} | {}", cell(row.rustytext), cell(row.libreoffice), cell(row.server));
    }
    let (slow, heavy) = misses(rows);
    let _ = writeln!(out, "\nNot faster than LibreOffice ({}):\n  {}", slow.len(), slow.join("\n  "));
    let _ = writeln!(out, "Over half of its memory ({}):\n  {}", heavy.len(), heavy.join("\n  "));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medians_and_misses() {
        let cost = |wall, pss| Cost { wall, cpu: wall, pss };
        let m = median(&[cost(3.0, 10), cost(1.0, 30), cost(2.0, 20)]);
        assert_eq!(m.map(|c| (c.wall, c.pss)), Some((2.0, 20)));
        let row = Row { rustytext: m, server: Some(cost(1.0, 100)), ..Row::default() };
        let (slow, heavy) = misses(&[row]);
        assert_eq!((slow.len(), heavy.len()), (1, 0));
    }
}
