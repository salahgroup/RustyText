use clap::Parser;
use rt_cli::args::Options;
use rt_cli::office::RustyText;
use std::process::ExitCode;

fn main() -> ExitCode {
    // Usage errors exit with code 2 here.
    let options = Options::parse();
    let office = RustyText { system_fonts: !options.bundled_fonts };
    let code = rt_cli::run(&options, &office, &mut std::io::stdout().lock(), &mut std::io::stderr().lock());
    ExitCode::from(code)
}
