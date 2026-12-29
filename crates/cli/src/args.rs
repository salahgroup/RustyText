//! The command line as typed.

use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

const CODES: &str = "Exit codes:
  0  done (compare: the documents look the same)
  1  compare: the documents differ
  2  the command line is wrong
  3  an input cannot be read: missing, unsupported, damaged or protected
  4  a result cannot be produced or written
With several inputs, every one is tried and the highest code is given.";

/// Converts, describes and compares office documents.
#[derive(Parser, Debug)]
#[command(name = "rustytext-cli", version, after_help = CODES)]
pub struct Options {
    /// Use only the fonts shipped with RustyText: same result on every machine.
    #[arg(long, global = true)]
    pub bundled_fonts: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Converts one or several documents. Existing outputs are replaced, inputs never.
    Convert(Convert),
    /// Shows what each document contains.
    Info(Info),
    /// Prints the text of each document.
    Text(Text),
    /// Compares the text and the look of two documents.
    Compare(Compare),
}

#[derive(Args, Debug)]
pub struct Convert {
    #[arg(required = true)]
    pub inputs: Vec<PathBuf>,
    /// Format to produce.
    #[arg(long, value_enum)]
    pub to: Target,
    /// File to write, or folder when there are several inputs [default: beside each input].
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Resolution of PNG pictures, one per page.
    #[arg(long, default_value_t = 96, value_parser = clap::value_parser!(u32).range(8..=1200))]
    pub dpi: u32,
}

#[derive(Args, Debug)]
pub struct Info {
    #[arg(required = true)]
    pub inputs: Vec<PathBuf>,
    /// One JSON array instead of text.
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct Text {
    #[arg(required = true)]
    pub inputs: Vec<PathBuf>,
}

#[derive(Args, Debug)]
pub struct Compare {
    pub first: PathBuf,
    pub second: PathBuf,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Pdf,
    Docx,
    Odt,
    Html,
    Md,
    Txt,
    Png,
}

impl Target {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Odt => "odt",
            Self::Html => "html",
            Self::Md => "md",
            Self::Txt => "txt",
            Self::Png => "png",
        }
    }
}
