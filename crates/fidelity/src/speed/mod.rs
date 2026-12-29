//! The same conversions in both programs, in turn, several times.

mod inputs;
mod process;
mod report;
mod server;

use clap::Parser;
use inputs::{BATCH, DOCUMENTS, FORMATS};
use process::Cost;
use report::{Row, median};
use server::Server;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(900);
const OUTPUTS: [&str; 4] = ["pdf", "docx", "odt", "txt"];

/// Measures conversions by RustyText and by LibreOffice.
#[derive(Parser)]
struct Options {
    /// Folder for the documents, the outputs and the results.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/speed"))]
    work: PathBuf,
    /// The RustyText command line [default: beside this program].
    #[arg(long)]
    cli: Option<PathBuf>,
    #[arg(long, default_value_t = 5)]
    rounds: usize,
    /// Only cases whose name, such as `p50 docx>pdf`, contains one of these.
    #[arg(long)]
    filter: Vec<String>,
    /// Only RustyText, to try a change quickly.
    #[arg(long)]
    alone: bool,
}

struct Bench {
    options: Options,
    soffice: PathBuf,
    cli: PathBuf,
}

/// One case: what to convert, how many files at once, into what.
struct Case {
    document: &'static str,
    pages: usize,
    input: &'static str,
    /// `open` only opens the document and looks at the memory.
    output: &'static str,
}

impl Case {
    fn name(&self) -> String {
        format!("{} {}>{}", self.document, self.input, self.output)
    }
}

fn cases() -> Vec<Case> {
    let mut all = Vec::new();
    for (document, pages) in DOCUMENTS {
        for input in FORMATS {
            all.extend(OUTPUTS.map(|output| Case { document, pages, input, output }));
            all.push(Case { document, pages, input, output: "open" });
        }
    }
    all.extend(FORMATS.map(|input| Case { document: "batch", pages: 1, input, output: "pdf" }));
    all
}

pub fn main() -> ExitCode {
    let options = Options::parse();
    match measure(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("speed: {e}");
            ExitCode::from(2)
        }
    }
}

fn measure(options: Options) -> Result<(), String> {
    fs::create_dir_all(&options.work).map_err(|e| e.to_string())?;
    let work = fs::canonicalize(&options.work).map_err(|e| e.to_string())?;
    let soffice = crate::tool::find_soffice().ok_or("LibreOffice not found: set SOFFICE to its `soffice` program")?;
    let beside = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("rustytext-cli");
    let cli = options.cli.clone().unwrap_or(beside);
    if !cli.is_file() {
        return Err(format!("{} is missing: build rt-cli first", cli.display()));
    }
    let bench = Bench { options: Options { work, ..options }, soffice, cli };
    let mut rows = Vec::new();
    for case in cases() {
        let wanted = &bench.options.filter;
        if !wanted.is_empty() && !wanted.iter().any(|f| case.name().contains(f.as_str())) {
            continue;
        }
        let row = bench.case(&case).unwrap_or_else(|e| Row {
            document: case.document.into(),
            input: case.input.into(),
            output: case.output.into(),
            errors: vec![e],
            ..Row::default()
        });
        eprintln!("{}", report::table(std::slice::from_ref(&row)).lines().nth(2).unwrap_or_default());
        row.errors.iter().for_each(|e| eprintln!("  {e}"));
        rows.push(row);
        // Written after each case: a full run is long and may be stopped.
        bench.write(&rows)?;
    }
    print!("{}", report::table(&rows));
    Ok(())
}

/// Pages of a PDF, as Poppler counts them.
fn pages(pdf: &Path) -> Option<u32> {
    let out = Command::new("pdfinfo").arg(pdf).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().find_map(|l| l.strip_prefix("Pages:"))?.trim().parse().ok()
}

fn folder(path: PathBuf) -> Result<PathBuf, String> {
    // Absent on the first run.
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    Ok(path)
}

impl Bench {
    fn write(&self, rows: &[Row]) -> Result<(), String> {
        let json = serde_json::to_string_pretty(rows).map_err(|e| e.to_string())?;
        let work = &self.options.work;
        fs::write(work.join("results.json"), json + "\n")
            .and_then(|()| fs::write(work.join("results.txt"), report::table(rows)))
            .map_err(|e| format!("cannot write the results: {e}"))
    }

    /// The files of a case: one document, or many copies of the letter.
    fn inputs(&self, case: &Case) -> Result<Vec<PathBuf>, String> {
        let work = &self.options.work;
        if case.document != "batch" {
            return inputs::prepare(&self.soffice, work, case.document, case.pages, case.input).map(|p| vec![p]);
        }
        let letter = inputs::prepare(&self.soffice, work, "letter", 1, case.input)?;
        let copies = folder(work.join("batch"))?;
        (0..BATCH)
            .map(|i| {
                let copy = copies.join(format!("{i:03}.{}", case.input));
                fs::copy(&letter, &copy).map(|_| copy).map_err(|e| e.to_string())
            })
            .collect()
    }

    fn ours(&self, case: &Case, inputs: &[PathBuf], out: &Path) -> Result<Cost, String> {
        let mut command = Command::new(&self.cli);
        if case.output == "open" {
            command.arg("info").args(inputs);
        } else {
            command.args(["convert", "--to", case.output, "-o"]).arg(out).args(inputs);
        }
        process::run(&mut command, TIMEOUT)
    }

    fn started(&self, case: &Case, inputs: &[PathBuf], out: &Path) -> Result<Cost, String> {
        let profile = self.options.work.join("profile");
        process::run(&mut inputs::convert_command(&self.soffice, &profile, inputs, case.output, out), TIMEOUT)
    }

    /// A server that has already converted one document, so that nothing is left to load.
    fn server(&self) -> Result<Server, String> {
        let letter = inputs::prepare(&self.soffice, &self.options.work, "letter", 1, "odt")?;
        let mut server = Server::start(&self.soffice, &self.options.work)?;
        let warm = self.options.work.join("warm.pdf");
        server.convert(&[(&letter, &warm)], inputs::export_filter("pdf"))?;
        Ok(server)
    }

    fn running(&self, case: &Case, server: &mut Option<Server>, inputs: &[PathBuf], out: &Path) -> Result<Cost, String> {
        // A document left open would make the next opening cheap: a new server each time.
        if case.output == "open" || server.is_none() {
            *server = None;
            *server = Some(self.server()?);
        }
        let server = server.as_mut().ok_or("no server")?;
        if case.output == "open" {
            return server.open(inputs.first().ok_or("no input")?);
        }
        let targets: Vec<PathBuf> =
            inputs.iter().map(|i| out.join(i.file_stem().unwrap_or_default()).with_extension(case.output)).collect();
        let jobs: Vec<(&Path, &Path)> = inputs.iter().map(PathBuf::as_path).zip(targets.iter().map(PathBuf::as_path)).collect();
        server.convert(&jobs, inputs::export_filter(case.output))
    }

    fn case(&self, case: &Case) -> Result<Row, String> {
        let inputs = self.inputs(case)?;
        let work = &self.options.work;
        let names = ["out-rustytext", "out-libreoffice", "out-server"];
        let [ours, cold, warm] = names.map(|n| folder(work.join(n)));
        let (ours, cold, warm) = (ours?, cold?, warm?);
        // With one input `-o` names the file, with several the folder.
        let stem = inputs.first().and_then(|i| i.file_stem()).unwrap_or_default();
        let target = if inputs.len() == 1 { ours.join(stem).with_extension(case.output) } else { ours.clone() };
        let mut server = None;
        let mut runs: [Vec<Cost>; 3] = Default::default();
        let mut errors: Vec<String> = Vec::new();
        for _ in 0..self.options.rounds.max(1) {
            let mut keep = |side: usize, result: Result<Cost, String>| match result {
                Ok(cost) => runs.get_mut(side).into_iter().for_each(|r| r.push(cost)),
                Err(e) if !errors.contains(&e) => errors.push(e),
                Err(_) => {}
            };
            keep(0, self.ours(case, &inputs, &target));
            if !self.options.alone {
                if case.output != "open" {
                    keep(1, self.started(case, &inputs, &cold));
                }
                keep(2, self.running(case, &mut server, &inputs, &warm));
            }
        }
        let counted = |folder: &Path| pages(&folder.join(stem).with_extension("pdf"));
        let pages = (case.output == "pdf").then(|| (counted(&ours).unwrap_or(0), counted(&cold).or_else(|| counted(&warm)).unwrap_or(0)));
        let [a, b, c] = runs.map(|r| median(&r));
        Ok(Row {
            document: case.document.into(),
            input: case.input.into(),
            output: case.output.into(),
            pages,
            rustytext: a,
            libreoffice: b,
            server: c,
            errors,
        })
    }
}
