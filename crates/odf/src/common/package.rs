//! The ZIP package of an OpenDocument file, read with limits and written with `mimetype` first.

use rt_core::{Error, Result};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Largest size of one member once decompressed.
pub const MAX_MEMBER: u64 = 128 << 20;
/// Largest size of all members once decompressed.
const MAX_TOTAL: u64 = 384 << 20;
const MAX_MEMBERS: usize = 20_000;

/// Members of a package, by path.
#[derive(Default)]
pub struct Package {
    pub files: BTreeMap<String, Vec<u8>>,
}

fn invalid(error: impl ToString) -> Error {
    Error::invalid("zip", error)
}

/// Reads `source` to the end unless it is longer than `limit`.
pub fn read_limited(source: impl Read, limit: u64, part: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    source.take(limit + 1).read_to_end(&mut out).map_err(|e| Error::invalid(part, e))?;
    if out.len() as u64 > limit { Err(Error::TooLarge(format!("{part}: too large once decompressed"))) } else { Ok(out) }
}

impl Package {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(invalid)?;
        if archive.len() > MAX_MEMBERS {
            return Err(Error::TooLarge("too many files in the archive".into()));
        }
        let mut files = BTreeMap::new();
        let mut left = MAX_TOTAL;
        for i in 0..archive.len() {
            let member = archive.by_index(i).map_err(invalid)?;
            if member.is_dir() {
                continue;
            }
            let name = member.name().map_err(invalid)?.into_owned();
            let data = read_limited(member, MAX_MEMBER.min(left), &name)?;
            left -= data.len() as u64;
            files.insert(name, data);
        }
        Ok(Self { files })
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }
}

/// Writes a package: `mimetype` first and stored, then the members and their manifest.
pub fn write(mimetype: &str, members: &[(String, String, &[u8])], folders: &[(String, String)]) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(6));
    let mut add = |name: &str, data: &[u8], options| -> Result<()> {
        zip.start_file(name, options).map_err(invalid)?;
        zip.write_all(data)?;
        Ok(())
    };
    add("mimetype", mimetype.as_bytes(), stored)?;
    let mut manifest = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\">",
    );
    let mut entry = |path: &str, mime: &str| {
        let e = crate::common::xml::Element::new("manifest:file-entry").with("manifest:full-path", path).with("manifest:media-type", mime);
        e.write(&mut manifest);
    };
    entry("/", mimetype);
    for (path, mime, data) in members {
        entry(path, mime);
        // Pictures are compressed already.
        let compressed = matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif");
        add(path, data, if compressed { stored } else { deflated })?;
    }
    folders.iter().for_each(|(path, mime)| entry(path, mime));
    manifest.push_str("</manifest:manifest>");
    add("META-INF/manifest.xml", manifest.as_bytes(), deflated)?;
    Ok(zip.finish().map_err(invalid)?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mimetype_comes_first_and_is_stored() {
        let bytes = write("application/x", &[("a.xml".into(), "text/xml".into(), b"<a/>")], &[]).unwrap_or_default();
        assert_eq!(&bytes[30..38], b"mimetype");
        assert_eq!(&bytes[38..51], b"application/x");
        assert_eq!(Package::read(&bytes).ok().and_then(|p| p.get("a.xml").map(<[u8]>::to_vec)), Some(b"<a/>".to_vec()));
    }

    #[test]
    fn a_zip_bomb_is_refused() {
        let zeros = std::io::repeat(0).take(MAX_MEMBER + 10);
        assert!(matches!(read_limited(zeros, MAX_MEMBER, "x"), Err(Error::TooLarge(_))));
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        assert!(zip.start_file("content.xml", SimpleFileOptions::default()).is_ok());
        let chunk = vec![0; 1 << 20];
        for _ in 0..=(MAX_MEMBER >> 20) {
            assert!(zip.write_all(&chunk).is_ok());
        }
        let bytes = zip.finish().map(Cursor::into_inner).unwrap_or_default();
        assert!(bytes.len() < 1 << 20);
        assert!(matches!(Package::read(&bytes), Err(Error::TooLarge(_))));
    }
}
