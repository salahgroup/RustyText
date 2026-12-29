use super::{Engine, Job};
use crate::tool;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const BATCH: usize = 40;
/// One LibreOffice at a time: several would exhaust the memory of a small machine.
static RUNNING: Mutex<()> = Mutex::new(());
static INSTANCES: AtomicU32 = AtomicU32::new(0);

/// The reference office, driven through its headless converter.
pub struct LibreOffice {
    program: PathBuf,
    /// Private directory: profile and staged files.
    home: PathBuf,
}

impl LibreOffice {
    pub fn new(program: PathBuf) -> Self {
        let number = INSTANCES.fetch_add(1, Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("rt-fidelity-{}-{number}", std::process::id()));
        Self { program, home }
    }

    /// Finds the program as [`tool::find_soffice`] does.
    pub fn find() -> Option<Self> {
        tool::find_soffice().map(Self::new)
    }

    /// Version line, part of the key of cached references.
    pub fn version(&self) -> Result<String, String> {
        let log = self.prepare("version")?.join("log");
        tool::run(self.command().arg("--version"), Duration::from_secs(120), &log)?;
        fs::read_to_string(&log)
            .ok()
            .and_then(|t| t.lines().find(|l| l.starts_with("LibreOffice")).map(str::to_owned))
            .ok_or_else(|| "LibreOffice did not give its version".into())
    }

    fn prepare(&self, name: &str) -> Result<PathBuf, String> {
        let dir = self.home.join(name);
        // A stale directory would hand old outputs to the next conversion.
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        }
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        Ok(dir)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.arg(format!("-env:UserInstallation={}", file_url(&self.home.join("profile")))).arg("--headless");
        command
    }

    /// Converts jobs sharing one input format and one output format.
    fn convert(&self, jobs: &[&Job], filter: &str, extension: &str) -> Vec<Result<(), String>> {
        let staged = self.prepare("in").and_then(|input| Ok((input, self.prepare("out")?)));
        let (input, output) = match staged {
            Ok(dirs) => dirs,
            Err(e) => return jobs.iter().map(|_| Err(e.clone())).collect(),
        };
        // Numbered copies: two inputs named alike would otherwise give one output.
        let mut names = Vec::new();
        let copies: Vec<Result<(), String>> = jobs
            .iter()
            .enumerate()
            .map(|(i, job)| {
                let source = job.input.extension().and_then(|e| e.to_str()).unwrap_or("bin");
                let name = input.join(format!("j{i}.{source}"));
                fs::copy(&job.input, &name).map_err(|e| format!("cannot read {}: {e}", job.input.display()))?;
                names.push(name);
                Ok(())
            })
            .collect();
        if names.is_empty() {
            return copies.into_iter().map(|c| c.and_then(|()| Err("nothing to convert".into()))).collect();
        }
        let mut command = self.command();
        command.args(["--convert-to", filter, "--outdir"]).arg(&output).args(&names);
        let timeout = Duration::from_secs(120 + 5 * jobs.len() as u64);
        let lock = RUNNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let outcome = tool::run(&mut command, timeout, &self.home.join("convert.log"));
        drop(lock);
        jobs.iter()
            .zip(copies)
            .enumerate()
            .map(|(i, (job, copy))| {
                copy?;
                let made = output.join(format!("j{i}.{extension}"));
                if made.is_file() {
                    return move_file(&made, &job.output);
                }
                Err(outcome.clone().err().unwrap_or_else(|| "LibreOffice produced nothing".into()))
            })
            .collect()
    }

    fn convert_all(&self, jobs: &[Job], filter_of: impl Fn(&str) -> &'static str) -> Vec<Result<(), String>> {
        let mut results: Vec<Result<(), String>> = jobs.iter().map(|_| Err("not converted".into())).collect();
        let extension = |job: &Job| job.output.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        let mut extensions: Vec<String> = jobs.iter().map(extension).collect();
        extensions.sort();
        extensions.dedup();
        for wanted in extensions {
            let indices: Vec<usize> = (0..jobs.len()).filter(|&i| extension(&jobs[i]) == wanted).collect();
            for chunk in indices.chunks(BATCH) {
                let batch: Vec<&Job> = chunk.iter().map(|&i| &jobs[i]).collect();
                let mut done = self.convert(&batch, filter_of(&wanted), &wanted);
                // One bad file can take the whole batch down: retry the missing ones alone.
                for (job, result) in batch.iter().zip(&mut done) {
                    if result.is_err() && batch.len() > 1 {
                        *result = self.convert(&[job], filter_of(&wanted), &wanted).pop().unwrap_or_else(|| Err("no result".into()));
                    }
                }
                for (&i, result) in chunk.iter().zip(done) {
                    results[i] = result;
                }
            }
        }
        results
    }
}

impl Engine for LibreOffice {
    fn name(&self) -> &'static str {
        "libreoffice"
    }

    fn export_pdf(&mut self, jobs: &[Job]) -> Vec<Result<(), String>> {
        self.convert_all(jobs, |_| "pdf")
    }

    fn resave(&mut self, jobs: &[Job]) -> Vec<Result<(), String>> {
        self.convert_all(jobs, |extension| match extension {
            "docx" => "docx:MS Word 2007 XML",
            _ => "odt:writer8",
        })
    }
}

impl Drop for LibreOffice {
    fn drop(&mut self) {
        // Nothing to do if the directory was never made or cannot be removed.
        let _ = fs::remove_dir_all(&self.home);
    }
}

fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("cannot write {}: {e}", to.display());
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(fail)?;
    }
    // The temporary directory may be on another file system.
    fs::copy(from, to).map(drop).map_err(fail)
}

fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_paths_are_urls() {
        assert_eq!(file_url(Path::new("/tmp/a b#é")), "file:///tmp/a%20b%23%C3%A9");
    }
}
