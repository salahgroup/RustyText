//! File dialogs and reading or writing, without blocking the interface.

use eframe::egui;
use rfd::{AsyncFileDialog, FileHandle};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Largest file read, against hostile or mistaken choices.
pub const MAX_FILE: u64 = 200 * 1024 * 1024;
const DOCUMENTS: [&str; 10] = ["odt", "fodt", "docx", "doc", "rtf", "html", "htm", "md", "markdown", "txt"];

pub enum Event {
    Opened {
        name: String,
        path: Option<PathBuf>,
        bytes: Vec<u8>,
    },
    Picture {
        name: String,
        bytes: Vec<u8>,
    },
    Dropped {
        name: String,
        bytes: Vec<u8>,
    },
    /// Where to write; `export` marks a PDF, which does not change what the document is.
    Target {
        handle: FileHandle,
        export: bool,
    },
    Failed(String),
    Cancelled,
}

pub struct Files {
    sender: Sender<Event>,
    receiver: Receiver<Event>,
}

impl Default for Files {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self { sender, receiver }
    }
}

#[cfg(not(target_arch = "wasm32"))]
use Send as MaybeSend;
#[cfg(target_arch = "wasm32")]
trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T> MaybeSend for T {}

#[cfg(not(target_arch = "wasm32"))]
fn spawn(future: impl std::future::Future<Output = ()> + Send + 'static) {
    std::thread::spawn(move || pollster::block_on(future));
}

#[cfg(target_arch = "wasm32")]
fn spawn(future: impl std::future::Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(future);
}

pub fn read_path(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("file too large".into());
    }
    Ok(bytes)
}

/// Writes beside the file then renames, so that a failure never destroys the old one.
pub fn write_path(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().ok_or_else(|| std::io::Error::other("no file name"))?;
    let mut temporary = name.to_os_string();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(temporary);
    let written = std::fs::write(&temporary, bytes).and_then(|()| {
        if let Ok(old) = std::fs::metadata(path) {
            std::fs::set_permissions(&temporary, old.permissions())?;
        }
        std::fs::rename(&temporary, path)
    });
    if written.is_err() {
        // Best effort: the error to report is the first one.
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

#[cfg(not(target_arch = "wasm32"))]
async fn read(handle: &FileHandle) -> Result<Vec<u8>, String> {
    read_path(handle.path())
}

#[cfg(target_arch = "wasm32")]
async fn read(handle: &FileHandle) -> Result<Vec<u8>, String> {
    Ok(handle.read().await)
}

#[cfg(not(target_arch = "wasm32"))]
fn path_of(handle: &FileHandle) -> Option<PathBuf> {
    Some(handle.path().to_owned())
}

#[cfg(target_arch = "wasm32")]
fn path_of(_handle: &FileHandle) -> Option<PathBuf> {
    None
}

impl Files {
    pub fn poll(&self) -> Vec<Event> {
        self.receiver.try_iter().collect()
    }

    fn send_when_done(&self, ctx: &egui::Context, future: impl std::future::Future<Output = Event> + MaybeSend + 'static) {
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        spawn(async move {
            // The receiver is gone only while closing.
            if sender.send(future.await).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub fn pick(&self, ctx: &egui::Context, picture: bool) {
        let dialog = if picture {
            AsyncFileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
        } else {
            AsyncFileDialog::new().add_filter("Documents", &DOCUMENTS).add_filter("*", &["*"])
        };
        let chosen = dialog.pick_file();
        self.send_when_done(ctx, async move {
            let Some(handle) = chosen.await else { return Event::Cancelled };
            let name = handle.file_name();
            match read(&handle).await {
                Ok(bytes) if picture => Event::Picture { name, bytes },
                Ok(bytes) => Event::Opened { name, path: path_of(&handle), bytes },
                Err(error) => Event::Failed(format!("{name}: {error}")),
            }
        });
    }

    /// Reads a file dropped on the window.
    pub fn receive_dropped(&self, ctx: &egui::Context, name: String, file: egui::DroppedFileHandle) {
        #[cfg(not(target_arch = "wasm32"))]
        self.send_when_done(ctx, async move {
            match read_path(file.path()) {
                Ok(bytes) => Event::Dropped { name, bytes },
                Err(error) => Event::Failed(format!("{name}: {error}")),
            }
        });
        #[cfg(target_arch = "wasm32")]
        self.send_when_done(ctx, async move {
            match file.bytes_async().await {
                Ok(bytes) if bytes.len() as u64 <= MAX_FILE => Event::Dropped { name, bytes },
                Ok(_) => Event::Failed(format!("{name}: file too large")),
                Err(error) => Event::Failed(format!("{name}: {error}")),
            }
        });
    }

    pub fn save_target(&self, ctx: &egui::Context, suggested: &str, export: bool) {
        let dialog = AsyncFileDialog::new().set_file_name(suggested);
        let dialog = if export {
            dialog.add_filter("PDF", &["pdf"])
        } else {
            dialog
                .add_filter("Word (.docx)", &["docx"])
                .add_filter("OpenDocument (.odt)", &["odt"])
                .add_filter("RTF", &["rtf"])
                .add_filter("HTML", &["html"])
                .add_filter("Markdown", &["md"])
                .add_filter("Texte / Text", &["txt"])
        };
        let chosen = dialog.save_file();
        self.send_when_done(ctx, async move {
            match chosen.await {
                Some(handle) => Event::Target { handle, export },
                None => Event::Cancelled,
            }
        });
    }

    /// Writes to the chosen place on disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn write(&self, _ctx: &egui::Context, handle: FileHandle, bytes: Vec<u8>) -> Result<Option<PathBuf>, String> {
        write_path(handle.path(), &bytes).map_err(|e| e.to_string())?;
        Ok(path_of(&handle))
    }

    /// Offers the file as a download.
    #[cfg(target_arch = "wasm32")]
    pub fn write(&self, ctx: &egui::Context, handle: FileHandle, bytes: Vec<u8>) -> Result<Option<PathBuf>, String> {
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        spawn(async move {
            // The receiver is gone only while closing.
            if let Err(error) = handle.write(&bytes).await
                && sender.send(Event::Failed(error.to_string())).is_ok()
            {
                ctx.request_repaint();
            }
        });
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_replaces_the_file_and_leaves_nothing_behind() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("rt-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("a.odt");
        write_path(&path, b"one")?;
        write_path(&path, b"two")?;
        assert_eq!(read_path(&path), Ok(b"two".to_vec()));
        assert_eq!(std::fs::read_dir(&dir)?.count(), 1);
        std::fs::remove_dir_all(&dir)
    }
}
