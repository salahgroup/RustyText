use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

/// Widest or highest picture read, in pixels.
const MAX_SIDE: u32 = 10_000;

/// Picture in RGB, 8 bits, from top to bottom.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 3]>,
}

impl Raster {
    pub fn filled(width: usize, height: usize, colour: [u8; 3]) -> Self {
        Self { width, height, pixels: vec![colour; width * height] }
    }

    pub fn get(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        (x < self.width && y < self.height).then(|| self.pixels.get(y * self.width + x).copied()).flatten()
    }

    pub fn set(&mut self, x: usize, y: usize, colour: [u8; 3]) {
        if x < self.width
            && y < self.height
            && let Some(pixel) = self.pixels.get_mut(y * self.width + x)
        {
            *pixel = colour;
        }
    }
}

/// Reads an 8 bit PNG, grey or colour, with or without alpha (laid over white).
pub fn read_png(path: &Path) -> Result<Raster, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = BufReader::new(File::open(path).map_err(|e| fail(&e))?);
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| fail(&e))?;
    let (width, height) = (reader.info().width, reader.info().height);
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(fail(&"picture too large"));
    }
    let size = reader.output_buffer_size().ok_or_else(|| fail(&"picture too large"))?;
    let mut buffer = vec![0; size];
    let info = reader.next_frame(&mut buffer).map_err(|e| fail(&e))?;
    buffer.truncate(info.buffer_size());
    Ok(Raster { width: width as usize, height: height as usize, pixels: rgb(&buffer, info.color_type.samples()) })
}

fn rgb(samples: &[u8], channels: usize) -> Vec<[u8; 3]> {
    // What Poppler writes: copied as it is, which matters in an unoptimised build.
    if channels == 3 {
        return samples.as_chunks::<3>().0.to_vec();
    }
    samples
        .chunks_exact(channels.max(1))
        .map(|c| {
            let colour = if channels == 4 { [c[0], c[1], c[2]] } else { [c[0]; 3] };
            let alpha = if channels == 2 || channels == 4 { u32::from(c[channels - 1]) } else { 255 };
            colour.map(|v| ((u32::from(v) * alpha + 255 * (255 - alpha)) / 255) as u8)
        })
        .collect()
}

/// Writes an RGB PNG.
pub fn write_png(path: &Path, raster: &Raster) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = BufWriter::new(File::create(path).map_err(|e| fail(&e))?);
    let mut encoder = png::Encoder::new(file, raster.width as u32, raster.height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| fail(&e))?;
    writer.write_image_data(raster.pixels.as_flattened()).map_err(|e| fail(&e))?;
    writer.finish().map_err(|e| fail(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparency_is_laid_over_white() {
        assert_eq!(rgb(&[0, 0, 0, 0, 10, 20, 30, 255], 4), [[255; 3], [10, 20, 30]]);
        assert_eq!(rgb(&[0, 127], 2), [[128; 3]]);
    }

    #[test]
    fn a_picture_comes_back_identical() {
        let path = std::env::temp_dir().join(format!("rt-raster-{}.png", std::process::id()));
        let mut picture = Raster::filled(5, 3, [255; 3]);
        picture.set(4, 2, [1, 2, 3]);
        picture.set(9, 9, [0; 3]);
        assert_eq!(write_png(&path, &picture), Ok(()));
        assert_eq!(read_png(&path), Ok(picture));
        assert!(read_png(Path::new("/nonexistent.png")).is_err());
        let _ = std::fs::remove_file(path);
    }
}
