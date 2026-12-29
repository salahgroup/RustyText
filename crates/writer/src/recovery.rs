//! Automatic copies of unsaved work, and their recovery after a crash.

use rt_document::Document;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Seconds between two copies.
pub const EVERY: f64 = 10.0;
const MAX_SIZE: u64 = 300 * 1024 * 1024;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub name: String,
    pub path: Option<PathBuf>,
    pub document: Document,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub file: PathBuf,
    pub snapshot: Snapshot,
}

pub fn encode(snapshot: &Snapshot) -> Option<Vec<u8>> {
    postcard::to_stdvec(snapshot).ok()
}

/// Gives every node an identity free in this process.
fn renew_ids(blocks: &mut [std::sync::Arc<rt_document::Block>]) {
    for block in blocks {
        match std::sync::Arc::make_mut(block) {
            rt_document::Block::Paragraph(p) => {
                p.id = rt_core::NodeId::new();
                for inline in &mut p.inlines {
                    if let rt_document::Inline::Drawing(d) = inline {
                        d.id = rt_core::NodeId::new();
                    }
                }
            }
            rt_document::Block::Table(t) => {
                t.id = rt_core::NodeId::new();
                for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                    cell.id = rt_core::NodeId::new();
                    renew_ids(&mut cell.blocks);
                }
            }
        }
    }
}

/// Key of the copy kept in the browser, which has no files.
pub const WEB_KEY: &str = "recovery";
/// Browsers keep a few megabytes; a larger copy is not attempted.
const MAX_TEXT: usize = 4 * 1024 * 1024;

/// A copy as text, or nothing if it would not fit in browser storage.
pub fn encode_text(snapshot: &Snapshot) -> String {
    use std::fmt::Write as _;
    let bytes = encode(snapshot).filter(|b| b.len() <= MAX_TEXT / 2).unwrap_or_default();
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut text, b| {
        // Writing into a String cannot fail.
        let _ = write!(text, "{b:02x}");
        text
    })
}

pub fn decode_text(text: &str) -> Option<Found> {
    if text.len() > MAX_TEXT {
        return None;
    }
    let digit = |b: u8| char::from(b).to_digit(16);
    let (pairs, odd) = text.as_bytes().as_chunks::<2>();
    let bytes: Option<Vec<u8>> = pairs.iter().map(|&[high, low]| Some((digit(high)? * 16 + digit(low)?) as u8)).collect();
    if !odd.is_empty() {
        return None;
    }
    Some(Found { file: PathBuf::new(), snapshot: decode(&bytes?)? })
}

/// Reads a copy and gives its nodes identities that are free in this process.
pub fn decode(bytes: &[u8]) -> Option<Snapshot> {
    let mut snapshot: Snapshot = postcard::from_bytes(bytes).ok()?;
    if snapshot.document.sections.is_empty() {
        return None;
    }
    for section in &mut snapshot.document.sections {
        section.id = rt_core::NodeId::new();
        renew_ids(&mut section.blocks);
    }
    Some(snapshot)
}

/// The copy of this process. A lock held while it runs tells the others that it is alive.
#[derive(Default)]
pub struct Recovery {
    place: Option<(PathBuf, std::fs::File)>,
    written: u64,
    at: f64,
    busy: std::sync::Arc<std::sync::Mutex<()>>,
}

impl Recovery {
    /// Prepares the folder and returns the copies left by processes that died.
    pub fn open(directory: Option<PathBuf>) -> (Self, Vec<Found>) {
        let Some(directory) = directory.filter(|d| std::fs::create_dir_all(d).is_ok()) else { return (Self::default(), Vec::new()) };
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&directory).into_iter().flatten().flatten() {
            let file = entry.path();
            if file.extension().is_none_or(|e| e != "rorec") || entry.metadata().map_or(true, |m| m.len() > MAX_SIZE) {
                continue;
            }
            let alive = std::fs::File::open(file.with_extension("lock")).is_ok_and(|lock| lock.try_lock().is_err());
            if alive {
                continue;
            }
            if let Some(snapshot) = std::fs::read(&file).ok().and_then(|b| decode(&b)) {
                found.push(Found { file, snapshot });
            }
        }
        let stamp = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let file = directory.join(format!("{}-{stamp}.rorec", std::process::id()));
        let lock = std::fs::File::create(file.with_extension("lock")).ok().filter(|l| l.try_lock().is_ok());
        (Self { place: lock.map(|l| (file, l)), ..Self::default() }, found)
    }

    /// Copies the document when it changed and enough time passed.
    pub fn save(&mut self, now: f64, version: u64, snapshot: impl FnOnce() -> Snapshot) {
        if version == self.written || now - self.at < EVERY {
            return;
        }
        (self.at, self.written) = (now, version);
        let Some((file, _)) = &self.place else { return };
        let (file, snapshot) = (file.clone(), snapshot());
        // Encoding a long document takes long enough to be felt while typing.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let busy = self.busy.clone();
            std::thread::spawn(move || {
                let _guard = busy.lock();
                store(&file, &snapshot);
            });
        }
        #[cfg(target_arch = "wasm32")]
        store(&file, &snapshot);
    }

    /// Writes a copy at once.
    pub fn write(&mut self, version: u64, snapshot: &Snapshot) {
        self.written = version;
        if let Some((file, _)) = &self.place {
            store(file, snapshot);
        }
    }

    /// The work is saved or deliberately dropped: no copy is needed.
    pub fn forget(&mut self) {
        self.written = 0;
        // A copy being written must not reappear afterwards.
        let _guard = self.busy.lock();
        if let Some((file, _)) = &self.place {
            // Missing is the wanted state.
            let _ = std::fs::remove_file(file);
        }
    }

    pub fn close(&mut self) {
        self.forget();
        if let Some((file, lock)) = self.place.take() {
            drop(lock);
            let _ = std::fs::remove_file(file.with_extension("lock"));
        }
    }
}

fn store(file: &std::path::Path, snapshot: &Snapshot) {
    if let Some(bytes) = encode(snapshot)
        && let Err(error) = crate::files::write_path(file, &bytes)
    {
        eprintln!("automatic save failed: {error}");
    }
}

pub fn delete(found: &Found) {
    for file in [found.file.clone(), found.file.with_extension("lock")] {
        let _ = std::fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        let document = crate::templates::build(crate::templates::Template::Report, crate::i18n::Lang::Fr);
        Snapshot { name: "Rapport".into(), path: None, document }
    }

    #[test]
    fn a_copy_of_a_dead_process_is_found_and_one_of_a_live_one_is_not() {
        let dir = std::env::temp_dir().join(format!("rt-recovery-{}", std::process::id()));
        let (mut first, found) = Recovery::open(Some(dir.clone()));
        assert!(found.is_empty());
        first.save(100.0, 2, snapshot);
        // The copy is written by another thread.
        let written =
            || std::fs::read_dir(&dir).into_iter().flatten().flatten().any(|e| e.path().extension().is_some_and(|x| x == "rorec"));
        (0..500).take_while(|_| !written()).for_each(|_| std::thread::sleep(std::time::Duration::from_millis(10)));
        assert!(Recovery::open(Some(dir.clone())).1.is_empty(), "still locked");
        drop(first);
        let (_, found) = Recovery::open(Some(dir.clone()));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].snapshot.document.plain_text(), snapshot().document.plain_text());
        found.iter().for_each(delete);
        assert!(Recovery::open(Some(dir.clone())).1.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_browser_copy_round_trips() {
        let text = encode_text(&snapshot());
        assert_eq!(decode_text(&text).map(|f| f.snapshot.name), Some("Rapport".into()));
        assert!(decode_text("zz").is_none() && decode_text("").is_none() && decode_text("é1").is_none());
    }

    #[test]
    fn damaged_copies_are_ignored() {
        let bytes = encode(&snapshot()).unwrap_or_default();
        assert!(decode(&bytes).is_some());
        assert!(decode(&bytes[..bytes.len() / 2]).is_none());
        assert!(decode(&[0xff; 64]).is_none());
    }
}
