use miniz_oxide::deflate::compress_to_vec;
use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    let dest = PathBuf::from(env::var_os("OUT_DIR").ok_or(io::ErrorKind::NotFound)?);
    let root = PathBuf::from("../../assets/dictionaries");
    println!("cargo:rerun-if-changed={}", root.display());
    for name in ["fr/fr", "en/en_US", "en/en_GB"] {
        let path = root.join(name);
        let tag = name.split('/').next_back().ok_or(io::ErrorKind::InvalidInput)?;
        for ext in ["aff", "dic", "hyph"] {
            let input = if ext == "hyph" { path.with_file_name(format!("hyph_{tag}.dic")) } else { path.with_extension(ext) };
            fs::write(dest.join(format!("{tag}.{ext}")), compress_to_vec(&fs::read(input)?, 6))?;
        }
    }

    // Keep only one small block of synonyms in memory per lookup.
    let data = fs::read_to_string(root.join("fr/thes_fr.dat"))?;
    let mut lines = data.lines().skip(1);
    let mut records = Vec::new();
    while let Some(header) = lines.next() {
        let Some((key, n)) = header.split_once('|') else { return Err(io::ErrorKind::InvalidData.into()) };
        let count = n.parse::<usize>().map_err(io::Error::other)?;
        let mut row = key.to_lowercase().replace('’', "'");
        for _ in 0..count {
            let line = lines.next().ok_or(io::ErrorKind::UnexpectedEof)?;
            row.push('\t');
            row.push_str(line);
        }
        records.push(row);
    }
    records.sort();
    let mut index = String::from("&[");
    for (i, chunk) in records.chunks(512).enumerate() {
        let Some(first) = chunk.first() else { continue };
        fs::write(dest.join(format!("syn{i}")), compress_to_vec(chunk.join("\n").as_bytes(), 6))?;
        let head = first.split_once('\t').map_or(first.as_str(), |(key, _)| key);
        index.push_str(&format!("({head:?},include_bytes!(\"syn{i}\") as &[u8]),"));
    }
    index.push(']');
    fs::write(dest.join("index.rs"), index)
}
