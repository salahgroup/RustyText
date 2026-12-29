//! What is being measured: an office that turns documents into PDF and saves them again.

mod libreoffice;
mod rustytext;

pub use libreoffice::LibreOffice;
pub use rustytext::RustyText;

use std::path::PathBuf;

/// One file to produce from another. The extension of `output` gives the wanted format.
#[derive(Clone, Debug)]
pub struct Job {
    pub input: PathBuf,
    pub output: PathBuf,
}

/// An office under test. Results come back in the order of the jobs.
pub trait Engine {
    fn name(&self) -> &'static str;
    /// Renders each input to the PDF `output`.
    fn export_pdf(&mut self, jobs: &[Job]) -> Vec<Result<(), String>>;
    /// Opens each input and saves it to `output`, for the round trip.
    fn resave(&mut self, jobs: &[Job]) -> Vec<Result<(), String>>;
}
