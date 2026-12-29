use super::{Package, Relationship, rels_name, resolve_target};
use crate::xml;
use rt_core::{Error, Result};
use std::io::{Cursor, Read};
use zip::ZipArchive;

const MAX_ENTRIES: usize = 10_000;
/// Decompressed size of the whole package.
const MAX_TOTAL: u64 = 512 << 20;
const MAX_XML_PART: u64 = 128 << 20;

fn zip_error(e: zip::result::ZipError) -> Error {
    Error::invalid("zip", e)
}

impl Package {
    /// Decompresses a package, within fixed limits.
    pub fn open(bytes: &[u8]) -> Result<Self> {
        Self::open_limited(bytes, MAX_TOTAL)
    }

    fn open_limited(bytes: &[u8], max_total: u64) -> Result<Self> {
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;
        if zip.len() > MAX_ENTRIES {
            return Err(Error::TooLarge("too many files in the archive".into()));
        }
        let mut package = Self::default();
        let mut total = 0;
        for index in 0..zip.len() {
            let entry = zip.by_index(index).map_err(zip_error)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().map_err(zip_error)?.trim_start_matches('/').replace('\\', "/");
            let limit = if name.ends_with(".xml") || name.ends_with(".rels") { MAX_XML_PART } else { max_total };
            let limit = limit.min(max_total - total);
            // The declared size cannot be trusted: read one byte past the limit.
            let mut data = Vec::new();
            entry.take(limit + 1).read_to_end(&mut data).map_err(|e| Error::invalid(&name, e))?;
            if data.len() as u64 > limit {
                return Err(Error::TooLarge(format!("{name} is too large once decompressed")));
            }
            total += data.len() as u64;
            package.parts.insert(name, data);
        }
        package.read_types()?;
        Ok(package)
    }

    fn read_types(&mut self) -> Result<()> {
        let part = "[Content_Types].xml";
        let bytes = self.parts.get(part).ok_or_else(|| Error::invalid(part, "missing"))?;
        for e in xml::parse(bytes, part)?.elements() {
            let Some(kind) = e.attr("ContentType") else { continue };
            if e.name == "Default" {
                if let Some(ext) = e.attr("Extension") {
                    self.types.defaults.insert(ext.to_ascii_lowercase(), kind.into());
                }
            } else if let Some(name) = e.attr("PartName") {
                self.types.overrides.insert(name.trim_start_matches('/').into(), kind.into());
            }
        }
        Ok(())
    }

    /// Relationships of a part; the empty name is the package itself.
    pub fn relationships(&self, part: &str) -> Result<Vec<Relationship>> {
        let name = rels_name(part);
        let Some(bytes) = self.parts.get(&name) else { return Ok(Vec::new()) };
        let root = xml::parse(bytes, &name)?;
        let relationship = |e: &xml::Element| {
            let external = e.attr("TargetMode") == Some("External");
            let target = e.attr("Target")?;
            let target = if external { target.to_owned() } else { resolve_target(part, target) };
            Some(Relationship { id: e.attr("Id")?.into(), kind: e.attr("Type")?.into(), target, external })
        };
        Ok(root.elements().filter_map(relationship).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_zip_bomb_is_refused() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("word/media/a.bin", zip::write::SimpleFileOptions::default()).unwrap_or_default();
        zip.write_all(&vec![0; 2 << 20]).unwrap_or_default();
        let bytes = zip.finish().map(Cursor::into_inner).unwrap_or_default();
        assert!(bytes.len() < 10_000);
        assert!(matches!(Package::open_limited(&bytes, 1 << 20), Err(Error::TooLarge(_))));
    }
}
