//! What went wrong, in words the user can act on, and the matching exit code.

use std::io::Write;
use std::path::Path;

pub const SUCCESS: u8 = 0;
/// `compare` found a difference.
pub const DIFFERENT: u8 = 1;
/// The command line asks for something impossible.
pub const USAGE: u8 = 2;
/// An input cannot be read.
pub const INPUT: u8 = 3;
/// A result cannot be produced or written.
pub const OUTPUT: u8 = 4;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Failure {
    code: u8,
    message: String,
}

impl Failure {
    pub fn usage(message: impl Into<String>) -> Self {
        Self { code: USAGE, message: message.into() }
    }
    pub fn input(path: &Path, reason: impl std::fmt::Display) -> Self {
        Self { code: INPUT, message: format!("{}: {reason}", path.display()) }
    }
    pub fn output(path: &Path, reason: impl std::fmt::Display) -> Self {
        Self { code: OUTPUT, message: format!("{}: {reason}", path.display()) }
    }
    pub fn code(&self) -> u8 {
        self.code
    }
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Prints a failure; nothing to do if the error stream is closed.
pub fn report(errors: &mut dyn Write, failure: &Failure) {
    let _ = writeln!(errors, "rustytext-cli: {}", failure.message);
}
