//! Runs the external programs, never longer than a given time.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where LibreOffice is: `$SOFFICE`, or else in the `PATH`.
pub fn find_soffice() -> Option<PathBuf> {
    std::env::var_os("SOFFICE").map(PathBuf::from).or_else(|| find_program("soffice"))
}

/// First file of that name in the `PATH`.
pub fn find_program(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(name)).find(|p| p.is_file())
}

/// Runs `command`, its output going to `log`; an error on failure or after `timeout`.
pub fn run(command: &mut Command, timeout: Duration, log: &Path) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let out = File::create(log).map_err(|e| format!("cannot write {}: {e}", log.display()))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut child = command.stdin(Stdio::null()).stdout(out).stderr(err).spawn().map_err(|e| format!("cannot start {program}: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("{program} failed ({status}), see {}", log.display())),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            result => {
                // Best effort: the process may have ended in between.
                let _ = child.kill();
                let _ = child.wait();
                return Err(match result {
                    Err(e) => format!("{program}: {e}"),
                    Ok(_) => format!("{program} did not finish within {} s", timeout.as_secs()),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_program_is_stopped() {
        let log = std::env::temp_dir().join(format!("rt-tool-{}.log", std::process::id()));
        let Some(sleep) = find_program("sleep") else { return };
        let start = Instant::now();
        let result = run(Command::new(sleep).arg("30"), Duration::from_millis(100), &log);
        assert!(result.is_err_and(|e| e.contains("did not finish")) && start.elapsed() < Duration::from_secs(5));
        let _ = std::fs::remove_file(log);
    }
}
