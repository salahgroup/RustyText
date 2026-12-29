//! Run in release mode with a BCP 47 tag and a UTF-8 corpus path.
use rt_core::Language;
use rt_language::{Dictionaries, hyphenate, synonyms};
use std::{env, fs, hint::black_box, time::Instant};

fn memory() {
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines().filter(|s| s.starts_with("VmRSS") || s.starts_with("VmHWM")) {
            println!("{line}")
        }
    }
}

fn main() -> std::io::Result<()> {
    let mut args = env::args().skip(1);
    let lang = Language(args.next().unwrap_or_default());
    let text = fs::read_to_string(args.next().unwrap_or_default())?;
    let page = text.split_whitespace().take(400).collect::<Vec<_>>().join(" ");
    let d = Dictionaries::bundled();
    memory();
    let start = Instant::now();
    black_box(d.check(&page, &lang));
    println!("Cold {:?}", start.elapsed());
    let start = Instant::now();
    for _ in 0..100 {
        black_box(d.check(&page, &lang));
    }
    println!("Warm mean {:?}", start.elapsed() / 100);
    black_box(hyphenate("international", &lang));
    black_box(synonyms("heureux", &lang));
    let samples = if lang.0.starts_with("fr") {
        ["bonjor", "ortografe", "l’écolle", "maiosn", "anticonstitutionelle"]
    } else {
        ["helllo", "langauge", "writting", "mispeled", "internationl"]
    };
    for word in samples {
        let start = Instant::now();
        let words = d.suggest(word, &lang);
        println!("{word} {:?} {words:?}", start.elapsed());
    }
    memory();
    let errors = d.check(&text, &lang);
    println!("{} words, {} flagged", rt_language::statistics(&text).words, errors.len());
    println!("{:?}", errors.iter().take(100).filter_map(|r| text.get(r.clone())).collect::<Vec<_>>());
    Ok(())
}
