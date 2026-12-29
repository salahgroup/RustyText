//! `convert`: names the outputs, never overwrites an input, writes whole files or nothing.

use crate::args::{Convert, Target};
use crate::failure::Failure;
use crate::office::{Office, Pages, guard, read_file};
use rt_document::Document;
use rt_fidelity::extract::write_png;
use rt_files::Format;
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn convert(options: &Convert, office: &dyn Office, errors: &mut dyn Write) -> u8 {
    let mut files = Files::new(&options.inputs);
    crate::for_each(&options.inputs, errors, |input| one(options, office, input, &mut files))
}

fn one(options: &Convert, office: &dyn Office, input: &Path, files: &mut Files) -> Result<(), Failure> {
    let name = input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (document, _) = guard(|| office.open(&read_file(input)?, &name)).map_err(|e| Failure::input(input, e))?;
    let output = output_path(options, input)?;
    let failed = |e: rt_core::Error| Failure::output(&output, e);
    let format = match options.to {
        Target::Docx => Format::Docx,
        Target::Odt => Format::Odt,
        Target::Html => Format::Html,
        Target::Md => Format::Markdown,
        Target::Txt => Format::Text,
        Target::Pdf => {
            let bytes = guard(|| office.lay_out(&document, &name)?.pdf()).map_err(failed)?;
            return files.write(&output, &bytes);
        }
        Target::Png => return pictures(office, &document, &name, &output, options.dpi, files),
    };
    let bytes = guard(|| office.save(&document, format)).map_err(failed)?;
    files.write(&output, &bytes)
}

/// One picture per page: `name.png`, or `name-1.png` and so on.
fn pictures(office: &dyn Office, document: &Document, name: &str, output: &Path, dpi: u32, files: &mut Files) -> Result<(), Failure> {
    let mut pages: Box<dyn Pages> = guard(|| office.lay_out(document, name)).map_err(|e| Failure::output(output, e))?;
    let count = pages.count();
    for page in 0..count {
        let path = if count == 1 { output.to_owned() } else { numbered(output, page + 1) };
        let picture = guard(|| pages.draw(page, f64::from(dpi) / 72.0)).map_err(|e| Failure::output(&path, e))?;
        files.create(&path, |temporary| write_png(temporary, &picture))?;
    }
    Ok(())
}

fn numbered(path: &Path, number: usize) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}-{number}.{extension}"))
}

/// `-o` names a folder when it is one, ends with a separator or serves several inputs.
fn output_path(options: &Convert, input: &Path) -> Result<PathBuf, Failure> {
    let extension = options.to.extension();
    let Some(wanted) = &options.output else { return Ok(input.with_extension(extension)) };
    let folder = options.inputs.len() > 1 || wanted.is_dir() || wanted.as_os_str().to_string_lossy().ends_with(std::path::MAIN_SEPARATOR);
    if !folder {
        return Ok(wanted.clone());
    }
    if wanted.is_file() {
        return Err(Failure::usage(format!("{}: with several inputs, --output must be a folder", wanted.display())));
    }
    let stem = input.file_stem().ok_or_else(|| Failure::input(input, "no file name"))?;
    let mut name = stem.to_os_string();
    name.push(".");
    name.push(extension);
    Ok(wanted.join(name))
}

/// Keeps inputs safe and two inputs from writing the same file.
struct Files {
    inputs: BTreeSet<PathBuf>,
    written: BTreeSet<PathBuf>,
}

impl Files {
    fn new(inputs: &[PathBuf]) -> Self {
        Self { inputs: inputs.iter().filter_map(|p| fs::canonicalize(p).ok()).collect(), written: BTreeSet::new() }
    }

    fn write(&mut self, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
        self.create(path, |temporary| fs::write(temporary, bytes).map_err(|e| e.to_string()))
    }

    /// Has `fill` write a temporary file, then puts it in place.
    fn create(&mut self, path: &Path, fill: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), Failure> {
        if fs::canonicalize(path).is_ok_and(|p| self.inputs.contains(&p)) {
            return Err(Failure::output(path, "this is an input file, it is not replaced"));
        }
        if self.written.contains(path) {
            return Err(Failure::output(path, "already written for another input"));
        }
        let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        fs::create_dir_all(folder).map_err(|e| Failure::output(path, e))?;
        let temporary = folder.join(format!(".rustytext-{}.tmp", std::process::id()));
        let placed = fill(&temporary).and_then(|()| fs::rename(&temporary, path).map_err(|e| e.to_string()));
        if let Err(e) = placed {
            // It may never have been created.
            let _ = fs::remove_file(&temporary);
            return Err(Failure::output(path, e));
        }
        self.written.insert(path.to_owned());
        Ok(())
    }
}
