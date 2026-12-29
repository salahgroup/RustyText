//! Reading what a picture file announces, bounded against hostile files.

use image::{ImageReader, Limits};
use rt_core::{Error, Result};
use std::io::Cursor;

pub const MAX_BYTES: usize = 50 * 1024 * 1024;

fn reader(bytes: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooLarge("picture".into()));
    }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader)
}

/// MIME type and size in pixels, read from the header.
pub fn probe(bytes: &[u8]) -> Result<(&'static str, (u32, u32))> {
    let reader = reader(bytes)?;
    let mime = reader.format().map(|f| f.to_mime_type()).ok_or_else(|| Error::invalid("picture", "unknown format"))?;
    let size = reader.into_dimensions().map_err(|e| Error::invalid("picture", e))?;
    Ok((mime, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junk_is_an_error() {
        assert!(probe(b"not a picture").is_err());
        assert!(probe(b"\x89PNG\r\n\x1a\nbroken").is_err());
    }
}
