//! LibreOffice already running, driven through UNO: the fair comparison for small documents.

use super::inputs::import_filter;
use super::process::{Cost, processor, tree, watch};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const CLIENT: &str = include_str!("server.py");

pub struct Server {
    office: Child,
    client: Child,
    requests: ChildStdin,
    replies: BufReader<ChildStdout>,
}

impl Server {
    pub fn start(soffice: &Path, work: &Path) -> Result<Self, String> {
        let script = work.join("server.py");
        std::fs::write(&script, CLIENT).map_err(|e| e.to_string())?;
        let pipe = format!("rt-speed-{}", std::process::id());
        let mut office = Command::new(soffice)
            .arg(format!("-env:UserInstallation=file://{}", work.join("profile-server").display()))
            .args(["--headless", "--norestore"])
            .arg(format!("--accept=pipe,name={pipe};urp;"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start LibreOffice: {e}"))?;
        // LibreOffice ships the Python that can talk to it.
        let python = soffice.with_file_name("python");
        let client = Command::new(python).arg(&script).arg(&pipe).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
        let mut client = match client {
            Ok(client) => client,
            Err(e) => {
                stop(&mut office);
                return Err(format!("cannot start the Python of LibreOffice: {e}"));
            }
        };
        let (Some(requests), Some(replies)) = (client.stdin.take(), client.stdout.take()) else {
            stop(&mut office);
            return Err("no pipe to the client".into());
        };
        let mut server = Self { office, client, requests, replies: BufReader::new(replies) };
        server.reply()?;
        Ok(server)
    }

    fn reply(&mut self) -> Result<(), String> {
        let mut line = String::new();
        self.replies.read_line(&mut line).map_err(|e| e.to_string())?;
        match line.trim_end() {
            "ready" | "ok" => Ok(()),
            other => Err(format!("LibreOffice server: {other}")),
        }
    }

    fn request(&mut self, verb: &str, input: &Path, output: &Path, filter: &str) -> Result<(), String> {
        let infilter = import_filter(input).unwrap_or_default();
        writeln!(self.requests, "{verb}\t{}\t{infilter}\t{}\t{filter}", input.display(), output.display())
            .and_then(|()| self.requests.flush())
            .map_err(|e| e.to_string())?;
        self.reply()
    }

    /// Converts each pair in turn and measures the whole.
    pub fn convert(&mut self, jobs: &[(&Path, &Path)], filter: &str) -> Result<Cost, String> {
        let root = self.office.id();
        let before = processor(&tree(root));
        let start = Instant::now();
        let (result, pss) =
            watch(|| Some(root), || jobs.iter().try_for_each(|(input, output)| self.request("convert", input, output, filter)));
        let wall = start.elapsed().as_secs_f64();
        result?;
        Ok(Cost { wall, cpu: processor(&tree(root)) - before, pss })
    }

    /// Opens a document and keeps it: time and memory once it is there.
    pub fn open(&mut self, input: &Path) -> Result<Cost, String> {
        let root = self.office.id();
        let before = processor(&tree(root));
        let start = Instant::now();
        self.request("open", input, Path::new("-"), "")?;
        let wall = start.elapsed().as_secs_f64();
        Ok(Cost { wall, cpu: processor(&tree(root)) - before, pss: super::process::pss(&tree(root)) })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Asked to leave, LibreOffice takes its own processes with it. Best effort: nothing to report to from here.
        let _ = writeln!(self.requests, "quit").and_then(|()| self.requests.flush());
        let start = Instant::now();
        while matches!(self.office.try_wait(), Ok(None)) && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        for pid in tree(self.office.id()).into_iter().skip(1) {
            let _ = Command::new("kill").arg("-9").arg(pid.to_string()).status();
        }
        stop(&mut self.office);
        stop(&mut self.client);
    }
}

fn stop(child: &mut Child) {
    // It may have ended already.
    let _ = child.kill();
    let _ = child.wait();
}
