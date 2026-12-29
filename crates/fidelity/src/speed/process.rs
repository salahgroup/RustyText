//! Time, processor and memory of a process and of all its children.

use nix::sys::resource::{UsageWho, getrusage};
use std::collections::HashMap;
use std::fs;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What one run cost.
#[derive(Clone, Copy, Default, Debug, serde::Serialize)]
pub struct Cost {
    /// Seconds from start to end.
    pub wall: f64,
    /// Seconds of processor, user and system, children included.
    pub cpu: f64,
    /// Highest proportional set size of the process tree seen, in bytes.
    pub pss: u64,
}

/// Every process below `root`, `root` first.
pub fn tree(root: u32) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        if let Some(parent) = stat_field(pid, 1) {
            children.entry(parent as u32).or_default().push(pid);
        }
    }
    let mut all = vec![root];
    let mut next = 0;
    while let Some(&pid) = all.get(next) {
        all.extend(children.get(&pid).into_iter().flatten());
        next += 1;
    }
    all
}

/// Field of `/proc/PID/stat`, counted from the state (0) that follows the name.
fn stat_field(pid: u32, field: usize) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(") ")?.1.split(' ').nth(field)?.parse().ok()
}

/// Proportional set size of the processes, in bytes.
pub fn pss(pids: &[u32]) -> u64 {
    let one = |pid: &u32| {
        let rollup = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
        let line = rollup.lines().find_map(|l| l.strip_prefix("Pss:"))?;
        line.split_whitespace().next()?.parse::<u64>().ok()
    };
    pids.iter().filter_map(one).sum::<u64>() * 1024
}

/// Seconds of processor used so far by live processes, in the clock ticks of Linux (1/100 s).
pub fn processor(pids: &[u32]) -> f64 {
    let ticks = |&pid: &u32| (11..15).filter_map(|field| stat_field(pid, field)).sum::<u64>();
    pids.iter().map(ticks).sum::<u64>() as f64 / 100.0
}

/// Runs `work` while another thread keeps the highest Pss of the tree of `root()`.
pub fn watch<T>(root: impl Fn() -> Option<u32> + Sync, work: impl FnOnce() -> T) -> (T, u64) {
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let sampler = scope.spawn(|| {
            let (mut peak, mut pids, mut listed) = (0, Vec::new(), Instant::now());
            while !done.load(Ordering::Relaxed) {
                if let Some(root) = root() {
                    if pids.first() != Some(&root) {
                        (pids, listed) = (vec![root], Instant::now());
                    } else if listed.elapsed() > Duration::from_millis(20) {
                        // Listing every process is slower than reading a few of them.
                        (pids, listed) = (tree(root), Instant::now());
                    }
                    peak = peak.max(pss(&pids));
                }
                // A short conversion reaches its peak and ends within a few milliseconds.
                if listed.elapsed() > Duration::from_millis(5) {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            peak
        });
        let result = work();
        done.store(true, Ordering::Relaxed);
        (result, sampler.join().unwrap_or(0))
    })
}

fn children_processor() -> f64 {
    let Ok(usage) = getrusage(UsageWho::RUSAGE_CHILDREN) else { return 0.0 };
    let seconds = |t: nix::sys::time::TimeVal| t.tv_sec() as f64 + t.tv_usec() as f64 / 1e6;
    seconds(usage.user_time()) + seconds(usage.system_time())
}

/// Runs `command` to its end and measures it; an error when it fails or lasts more than `timeout`.
pub fn run(command: &mut Command, timeout: Duration) -> Result<Cost, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let before = children_processor();
    let start = Instant::now();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {program}: {e}"))?;
    let id = child.id();
    let (status, pss) = watch(
        || Some(id),
        || {
            loop {
                match child.try_wait() {
                    Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_micros(500)),
                    Ok(None) => {
                        // Best effort: it may end in between.
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(format!("{program} did not finish within {} s", timeout.as_secs()));
                    }
                    Ok(Some(status)) => return Ok(status),
                    Err(e) => return Err(format!("{program}: {e}")),
                }
            }
        },
    );
    let wall = start.elapsed().as_secs_f64();
    let status = status?;
    if !status.success() {
        return Err(format!("{program} failed ({status})"));
    }
    Ok(Cost { wall, cpu: children_processor() - before, pss })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_child_and_its_memory_are_seen() {
        let cost = run(Command::new("sh").args(["-c", "sleep 0.2; true"]), Duration::from_secs(10));
        assert!(cost.is_ok_and(|c| c.wall >= 0.2 && c.pss > 0));
        assert!(run(&mut Command::new("false"), Duration::from_secs(10)).is_err());
    }
}
