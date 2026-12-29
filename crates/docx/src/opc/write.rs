use super::{Package, Relationship, relative_target, rels_name};
use crate::xml::{self, Element};
use rt_core::{Error, Result};
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELS_TYPE: &str = "application/vnd.openxmlformats-package.relationships+xml";

impl Package {
    /// Stores the relationships of `source`; the empty name is the package itself.
    pub fn set_relationships(&mut self, source: &str, relationships: &[Relationship]) {
        if relationships.is_empty() {
            return;
        }
        let mut root = Element::new("Relationships").with("xmlns", RELS_NS);
        for r in relationships {
            let target = if r.external { r.target.clone() } else { relative_target(source, &r.target) };
            let mut e = Element::new("Relationship").with("Id", &r.id).with("Type", &r.kind).with("Target", target);
            if r.external {
                e = e.with("TargetMode", "External");
            }
            root.push(e);
        }
        self.parts.insert(rels_name(source), xml::document(root));
    }

    fn content_types(&self) -> Vec<u8> {
        let mut root = Element::new("Types").with("xmlns", TYPES_NS);
        let mut defaults = self.types.defaults.clone();
        defaults.insert("rels".into(), RELS_TYPE.into());
        defaults.insert("xml".into(), "application/xml".into());
        for (extension, kind) in defaults {
            root.push(Element::new("Default").with("Extension", extension).with("ContentType", kind));
        }
        for (name, kind) in &self.types.overrides {
            if self.parts.contains_key(name) {
                root.push(Element::new("Override").with("PartName", format!("/{name}")).with("ContentType", kind));
            }
        }
        xml::document(root)
    }

    /// Compresses the package, content types first.
    pub fn save(&self) -> Result<Vec<u8>> {
        let failed = |e: zip::result::ZipError| Error::invalid("zip", e);
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let types = self.content_types();
        let others = self.parts.iter().filter(|(n, _)| *n != "[Content_Types].xml").map(|(n, b)| (n.as_str(), b));
        for (name, bytes) in std::iter::once(("[Content_Types].xml", &types)).chain(others) {
            zip.start_file(name, options).map_err(failed)?;
            zip.write_all(bytes)?;
        }
        Ok(zip.finish().map_err(failed)?.into_inner())
    }
}
