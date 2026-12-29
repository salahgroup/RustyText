//! Lists the documents to measure.

use std::fs;
use std::path::{Path, PathBuf};

/// Extensions taken as documents.
const EXTENSIONS: [&str; 5] = ["odt", "docx", "fodt", "rtf", "ott"];
const MAX_DEPTH: usize = 8;

/// One document of a collection; its topic is the folder it is in.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Entry {
    /// Path from the root of the collection, with `/`.
    pub name: String,
    pub topic: String,
    pub path: PathBuf,
}

/// Every document under `root`, sorted by name.
pub fn discover(root: &Path) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    walk(root, root, 0, &mut entries)?;
    entries.sort();
    Ok(entries)
}

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<Entry>) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let list = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    for item in list {
        let path = item.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk(root, &path, depth + 1, out)?;
            continue;
        }
        let known = path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.contains(&e));
        let Ok(relative) = path.strip_prefix(root) else { continue };
        if !known {
            continue;
        }
        let name = relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
        let topic = name.rsplit_once('/').map_or("", |(topic, _)| topic).to_owned();
        out.push(Entry { name, topic, path });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_collection_is_complete() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
        let entries = discover(&root).unwrap_or_default();
        assert!(entries.len() >= 60);
        for entry in &entries {
            let twin = match entry.name.rsplit_once('.') {
                Some((stem, "odt")) => format!("{stem}.docx"),
                Some((stem, _)) => format!("{stem}.odt"),
                None => String::new(),
            };
            assert!(entries.iter().any(|e| e.name == twin), "{} has no twin", entry.name);
        }
        let size: u64 = entries.iter().filter_map(|e| fs::metadata(&e.path).ok()).map(|m| m.len()).sum();
        assert!(size < 5 << 20, "{size} bytes");
        assert!(entries.iter().any(|e| e.topic == "tables"));
    }
}
