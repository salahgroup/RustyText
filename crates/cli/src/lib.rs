//! `rustytext-cli`: converts, describes and compares documents without any window.

pub mod args;
pub mod compare;
pub mod convert;
pub mod failure;
pub mod info;
pub mod office;

use args::{Command, Options};
use failure::Failure;
use office::Office;
use std::io::Write;

/// Runs one command and gives the exit code.
pub fn run(options: &Options, office: &dyn Office, out: &mut dyn Write, errors: &mut dyn Write) -> u8 {
    let result = match &options.command {
        Command::Convert(convert) => Ok(convert::convert(convert, office, errors)),
        Command::Info(info) => Ok(info::info(info, office, out, errors)),
        Command::Text(text) => Ok(info::text(text, office, out, errors)),
        Command::Compare(compare) => compare::compare(compare, office, out),
    };
    result.unwrap_or_else(|failure| {
        failure::report(errors, &failure);
        failure.code()
    })
}

/// Runs `work` on every input, goes on after a failure and keeps the worst exit code.
fn for_each<T>(inputs: &[T], errors: &mut dyn Write, mut work: impl FnMut(&T) -> Result<(), Failure>) -> u8 {
    let mut code = failure::SUCCESS;
    for input in inputs {
        if let Err(failure) = work(input) {
            failure::report(errors, &failure);
            code = code.max(failure.code());
        }
    }
    code
}
