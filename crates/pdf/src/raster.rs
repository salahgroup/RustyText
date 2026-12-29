//! Decodes pictures before krilla sees them, so that a damaged one cannot fail the export.

use image::{ColorType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use krilla::image::{BitsPerComponent, CustomImage, Image, ImageColorspace};
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::sync::Arc;

/// Pixels of one picture; more would take gigabytes.
const MAX_PIXELS: u64 = 64_000_000;
const MAX_SIDE: u32 = 30_000;

/// A decoded picture, its pixels kept until the file is written.
#[derive(Clone)]
struct Pixels {
    /// The file it comes from: its identity, so that equal pictures are written once.
    source: Arc<Vec<u8>>,
    size: (u32, u32),
    gray: bool,
    color: Arc<Vec<u8>>,
    alpha: Option<Arc<Vec<u8>>>,
    profile: Option<Arc<Vec<u8>>>,
}

impl Hash for Pixels {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.source.hash(state);
    }
}

impl CustomImage for Pixels {
    fn color_channel(&self) -> &[u8] {
        &self.color
    }
    fn alpha_channel(&self) -> Option<&[u8]> {
        self.alpha.as_deref().map(Vec::as_slice)
    }
    fn bits_per_component(&self) -> BitsPerComponent {
        BitsPerComponent::Eight
    }
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn icc_profile(&self) -> Option<&[u8]> {
        self.profile.as_deref().map(Vec::as_slice)
    }
    fn color_space(&self) -> ImageColorspace {
        if self.gray { ImageColorspace::Luma } else { ImageColorspace::Rgb }
    }
}

/// What is left of the budget of decoded bytes of one export.
pub struct Budget(pub u64);

struct Decoded {
    image: DynamicImage,
    profile: Option<Vec<u8>>,
}

fn decode(bytes: &[u8], budget: &mut Budget) -> Option<Decoded> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > MAX_PIXELS || decoder.total_bytes() > budget.0 {
        return None;
    }
    budget.0 -= decoder.total_bytes();
    let profile = decoder.icc_profile().ok().flatten();
    let image = DynamicImage::from_decoder(decoder).ok()?;
    Some(Decoded { image, profile })
}

/// A picture of any supported raster format, or `None` when it is damaged, too big or unknown.
pub fn load(bytes: &[u8], archive: bool, budget: &mut Budget) -> Option<Image> {
    let format = image::guess_format(bytes).ok()?;
    if format == ImageFormat::Jpeg {
        return jpeg(bytes, archive, budget);
    }
    pixels(bytes, decode(bytes, budget)?)
}

/// JPEG files are copied as they are; decoding them only checks them.
fn jpeg(bytes: &[u8], archive: bool, budget: &mut Budget) -> Option<Image> {
    // A cut file still decodes, to a partly gray picture: the end marker tells. A thumbnail has its own, hence
    // the search from the last scan.
    let scan = bytes.windows(2).rposition(|w| w == [0xFF, 0xDA])?;
    if !bytes[scan..].windows(2).any(|w| w == [0xFF, 0xD9]) {
        return None;
    }
    let before = budget.0;
    let mut decoded = decode(bytes, budget)?;
    // PDF/A has no plain CMYK: such a picture is converted, and its profile no longer describes it.
    if archive && components(bytes) == Some(4) {
        decoded.profile = None;
        return pixels(bytes, decoded);
    }
    // The pixels are dropped here, they do not count.
    budget.0 = before;
    Image::from_jpeg(Arc::new(bytes.to_vec()).into(), false).ok()
}

/// Number of color channels announced by the frame header of a JPEG.
fn components(bytes: &[u8]) -> Option<u8> {
    let mut at = 2;
    loop {
        let (&[0xFF, marker], rest) = bytes.get(at..)?.split_first_chunk::<2>()? else { return None };
        // Start of frame, except the table markers of the same range.
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            return rest.get(7).copied().filter(|_| rest.len() > 7);
        }
        at += match marker {
            0xFF => 1,
            _ => 2 + usize::from(u16::from_be_bytes(*rest.first_chunk::<2>()?)),
        };
    }
}

fn pixels(bytes: &[u8], decoded: Decoded) -> Option<Image> {
    let Decoded { image, profile } = decoded;
    let size = (image.width(), image.height());
    let gray = matches!(image.color(), ColorType::L8 | ColorType::La8 | ColorType::L16 | ColorType::La16);
    let has_alpha = image.color().has_alpha();
    let (color, alpha) = match (gray, has_alpha) {
        (true, false) => (image.into_luma8().into_raw(), None),
        (true, true) => split(&image.into_luma_alpha8().into_raw(), 2),
        (false, false) => (image.into_rgb8().into_raw(), None),
        (false, true) => split(&image.into_rgba8().into_raw(), 4),
    };
    let picture = Pixels {
        source: Arc::new(bytes.to_vec()),
        size,
        gray,
        color: Arc::new(color),
        alpha: alpha.map(Arc::new),
        profile: profile.map(Arc::new),
    };
    Image::from_custom(picture, false).ok()
}

/// Separates the last channel; an opaque one is not kept.
fn split(data: &[u8], channels: usize) -> (Vec<u8>, Option<Vec<u8>>) {
    let color = data.chunks_exact(channels).flat_map(|p| p.iter().take(channels - 1).copied()).collect();
    let alpha: Vec<u8> = data.chunks_exact(channels).filter_map(|p| p.last().copied()).collect();
    (color, alpha.iter().any(|a| *a != 255).then_some(alpha))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(format: ImageFormat) -> Vec<u8> {
        let image = DynamicImage::ImageRgb8(image::RgbImage::from_fn(16, 8, |x, y| image::Rgb([x as u8 * 16, y as u8 * 32, 9])));
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, format).map(|()| out.into_inner()).unwrap_or_default()
    }

    #[test]
    fn every_format_is_read_and_cut_files_are_refused() {
        use ImageFormat::{Bmp, Gif, Jpeg, Png, Tiff, WebP};
        for format in [Png, Jpeg, Gif, WebP, Bmp, Tiff] {
            let bytes = encoded(format);
            let size = |b: &[u8]| load(b, false, &mut Budget(1 << 20)).map(|i| i.size());
            assert_eq!(size(&bytes), Some((16, 8)), "{format:?}");
            assert_eq!(size(&bytes[..bytes.len() / 2]), None, "{format:?} cut");
        }
    }

    #[test]
    fn huge_pictures_and_spent_budgets_are_refused() {
        // Header of a 30000 x 30000 BMP without its pixels.
        let mut huge = encoded(ImageFormat::Bmp);
        huge[18..22].copy_from_slice(&30_000u32.to_le_bytes());
        huge[22..26].copy_from_slice(&30_000u32.to_le_bytes());
        assert!(load(&huge, false, &mut Budget(u64::MAX)).is_none());
        assert!(load(&encoded(ImageFormat::Png), false, &mut Budget(10)).is_none());
    }

    #[test]
    fn channels_are_read_from_the_frame_header() {
        assert_eq!(components(&encoded(ImageFormat::Jpeg)), Some(3));
        assert_eq!(components(include_bytes!("../tests/data/cmyk.jpg")), Some(4));
        assert_eq!(components(&[0xFF, 0xD8, 0xFF, 0xC0, 0]), None);
        assert_eq!(components(b"not a jpeg"), None);
    }

    #[test]
    fn opaque_alpha_is_dropped() {
        assert_eq!(split(&[1, 255, 2, 255], 2), (vec![1, 2], None));
        assert_eq!(split(&[1, 0, 2, 255], 2), (vec![1, 2], Some(vec![0, 255])));
    }
}
