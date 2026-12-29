//! What a picture file says about itself: its type and its natural size.

use rt_core::{Length, Size};

pub fn mime(path: &str, bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'B', b'M', ..] => "image/bmp",
        _ if path.ends_with(".svg") => "image/svg+xml",
        _ if path.ends_with(".xml") => "text/xml",
        _ if path.ends_with(".wmf") => "image/wmf",
        _ if path.ends_with(".emf") => "image/emf",
        _ if path.ends_with(".tif") || path.ends_with(".tiff") => "image/tiff",
        _ => "application/octet-stream",
    }
}

pub fn extension(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        "image/svg+xml" => "svg",
        "image/wmf" => "wmf",
        "image/emf" => "emf",
        "image/tiff" => "tif",
        _ => "bin",
    }
}

fn be(bytes: &[u8], at: usize, len: usize) -> Option<u32> {
    let part = bytes.get(at..at.checked_add(len)?)?;
    Some(part.iter().fold(0, |v, b| (v << 8) | u32::from(*b)))
}

/// Size the picture has when nothing scales it, at its own resolution or 96 dpi. PNG, JPEG and GIF only.
pub fn natural_size(bytes: &[u8]) -> Option<Size> {
    let (mut dpi_x, mut dpi_y) = (96.0, 96.0);
    let (width, height) = match mime("", bytes) {
        "image/png" => {
            let mut at = 8;
            while let (Some(len), Some(kind)) = (be(bytes, at, 4), bytes.get(at + 4..at + 8)) {
                if kind == b"pHYs" && bytes.get(at + 16) == Some(&1) {
                    dpi_x = f64::from(be(bytes, at + 8, 4)?) * 0.0254;
                    dpi_y = f64::from(be(bytes, at + 12, 4)?) * 0.0254;
                }
                if kind == b"IDAT" {
                    break;
                }
                at = at.checked_add(12 + len as usize)?;
            }
            (be(bytes, 16, 4)?, be(bytes, 20, 4)?)
        }
        "image/gif" => {
            let le = |at: usize| Some(u32::from(*bytes.get(at)?) | u32::from(*bytes.get(at + 1)?) << 8);
            (le(6)?, le(8)?)
        }
        "image/jpeg" => {
            let mut at = 2;
            loop {
                if *bytes.get(at)? != 0xFF {
                    return None;
                }
                let marker = *bytes.get(at + 1)?;
                let len = be(bytes, at + 2, 2)? as usize;
                if marker == 0xE0 && bytes.get(at + 4..at + 8) == Some(b"JFIF") {
                    let factor = match bytes.get(at + 11)? {
                        1 => 1.0,
                        2 => 2.54,
                        _ => 0.0,
                    };
                    if factor > 0.0 {
                        dpi_x = f64::from(be(bytes, at + 12, 2)?) * factor;
                        dpi_y = f64::from(be(bytes, at + 14, 2)?) * factor;
                    }
                }
                if matches!(marker, 0xC0..=0xC3) {
                    break (be(bytes, at + 7, 2)?, be(bytes, at + 5, 2)?);
                }
                at = at.checked_add(2 + len)?;
            }
        }
        _ => return None,
    };
    let inches = |pixels: u32, dpi: f64| Length::inches(f64::from(pixels.min(1 << 20)) / if dpi >= 1.0 { dpi } else { 96.0 });
    Some(Size::new(inches(width, dpi_x), inches(height, dpi_y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_size_uses_its_resolution() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\xc8\0\0\0\x64\x08\x02\0\0\0????".to_vec();
        assert_eq!(natural_size(&png).map(|s| s.width), Some(Length::inches(200.0 / 96.0)));
        png.extend(b"\0\0\0\x09pHYs\0\0\x2e\x23\0\0\x2e\x23\x01????");
        assert_eq!(natural_size(&png).map(|s| (s.width.to_inches() * 300.0).round()), Some(200.0));
        assert_eq!(natural_size(b"\xff\xd8\xff"), None);
    }
}
