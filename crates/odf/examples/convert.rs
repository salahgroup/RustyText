//! Reads an OpenDocument text and writes it again: `convert input output [password]`.
//! With `portrait` as output, prints the document as the model holds it.

use rt_core::Result;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output, password @ ..] = args.as_slice() else {
        eprintln!("usage: convert <input> <output.odt|output.fodt|portrait> [password]");
        return Ok(());
    };
    let bytes = std::fs::read(input)?;
    let started = std::time::Instant::now();
    let doc = match password.first() {
        Some(p) => rt_odf::read_with_password(&bytes, p)?,
        None => rt_odf::read(&bytes)?,
    };
    eprintln!("read in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    if output == "portrait" {
        println!("{doc:#?}");
        return Ok(());
    }
    let started = std::time::Instant::now();
    let written = match output.rsplit_once('.') {
        Some((_, "fodt")) => rt_odf::write_flat(&doc)?,
        Some((_, "ott")) => rt_odf::write_template(&doc)?,
        _ => rt_odf::write(&doc)?,
    };
    eprintln!("written in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    std::fs::write(output, written)?;
    Ok(())
}
