//! The parts of RustyText the commands need, behind a trait so that the commands can be tested alone.

use rt_core::{Error, Result, Size};
use rt_document::Document;
use rt_fidelity::extract::Raster;
use rt_files::Format;
use rt_fonts::FontStore;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Largest input read.
const MAX_INPUT: u64 = 512 << 20;
/// Largest picture drawn, in pixels.
const MAX_PIXELS: f64 = 100_000_000.0;

pub trait Office {
    fn open(&self, bytes: &[u8], name: &str) -> Result<(Document, Format)>;
    fn save(&self, document: &Document, format: Format) -> Result<Vec<u8>>;
    fn lay_out<'a>(&self, document: &'a Document, name: &str) -> Result<Box<dyn Pages + 'a>>;
}

/// A document laid out on its pages.
pub trait Pages {
    /// At least one.
    fn count(&self) -> usize;
    fn size(&self, page: usize) -> Option<Size>;
    fn pdf(&self) -> Result<Vec<u8>>;
    /// The page over white, `scale` in pixels per point.
    fn draw(&mut self, page: usize, scale: f64) -> Result<Raster>;
}

/// Pixels of a page at this scale, refused when it would exhaust the memory.
pub fn check_picture(size: Size, scale: f64) -> Result<()> {
    let pixels = size.width.to_pt() * scale * size.height.to_pt() * scale;
    if pixels > MAX_PIXELS {
        return Err(Error::TooLarge(format!("a page of {pixels:.0} pixels; lower the resolution")));
    }
    Ok(())
}

/// Reads a whole regular file, within the size limit.
pub fn read_file(path: &std::path::Path) -> Result<Vec<u8>> {
    use std::io::Read;
    // A pipe or a device could block or never end.
    if !std::fs::metadata(path)?.is_file() {
        return Err(Error::Unsupported("not a regular file".into()));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MAX_INPUT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err(Error::TooLarge(format!("more than {} MiB", MAX_INPUT >> 20)));
    }
    Ok(bytes)
}

/// Turns a crash of the library into an error, so that the other files are still handled.
pub fn guard<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(Error::Unsupported("internal error of RustyText while handling this file".into())))
}

/// The real thing.
pub struct RustyText {
    pub system_fonts: bool,
}

impl Office for RustyText {
    fn open(&self, bytes: &[u8], name: &str) -> Result<(Document, Format)> {
        rt_files::open(bytes, name)
    }

    fn save(&self, document: &Document, format: Format) -> Result<Vec<u8>> {
        rt_files::save(document, format)
    }

    fn lay_out<'a>(&self, document: &'a Document, name: &str) -> Result<Box<dyn Pages + 'a>> {
        let fonts = if self.system_fonts { FontStore::with_system() } else { FontStore::bundled() };
        let mut engine = rt_layout::Engine::new(fonts);
        engine.options.file_name = Some(name.to_owned());
        engine.options.now = now();
        engine.options.printing = true;
        engine.set_hyphenator(Some(std::sync::Arc::new(rt_language::hyphenate)));
        let layout = engine.layout(document);
        if layout.pages.is_empty() {
            return Err(Error::Unsupported("the layout produced no page".into()));
        }
        Ok(Box::new(LaidOut { document, engine, layout, renderer: rt_render::Renderer::default() }))
    }
}

/// Days since 1970 and minutes since midnight, in UTC.
fn now() -> (i64, u32) {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    ((seconds / 86_400) as i64, (seconds % 86_400 / 60) as u32)
}

struct LaidOut<'a> {
    document: &'a Document,
    engine: rt_layout::Engine,
    layout: rt_layout::Layout,
    renderer: rt_render::Renderer,
}

impl Pages for LaidOut<'_> {
    fn count(&self) -> usize {
        self.layout.pages.len()
    }

    fn size(&self, page: usize) -> Option<Size> {
        self.layout.pages.get(page).map(|p| p.size)
    }

    fn pdf(&self) -> Result<Vec<u8>> {
        let options = rt_pdf::PdfOptions::default();
        let language = Some(&self.document.settings.language);
        rt_pdf::write_in_language(&self.layout.pages, &self.document.media, &self.engine.fonts, &self.document.meta, &options, language)
    }

    fn draw(&mut self, page: usize, scale: f64) -> Result<Raster> {
        let page = self.layout.pages.get(page).ok_or_else(|| Error::invalid("page", "out of range"))?;
        check_picture(page.size, scale)?;
        let image = self.renderer.page(page, &self.document.media, &self.engine.fonts, scale);
        over_white(&image).ok_or_else(|| Error::Unsupported("the renderer drew nothing".into()))
    }
}

/// `None` when the image is empty or its buffer does not fit its size.
fn over_white(image: &rt_render::Image) -> Option<Raster> {
    let (width, height) = (image.width as usize, image.height as usize);
    if width == 0 || height == 0 || image.pixels.len() != width.checked_mul(height)?.checked_mul(4)? {
        return None;
    }
    let blend = |v: u8, alpha: u8| ((u32::from(v) * u32::from(alpha) + 255 * u32::from(255 - alpha)) / 255) as u8;
    let pixels = image.pixels.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| [blend(r, a), blend(g, a), blend(b, a)]);
    Some(Raster { width, height, pixels: pixels.collect() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rt_core::Length;

    #[test]
    fn a_picture_is_laid_over_white() {
        let image = rt_render::Image { width: 2, height: 1, pixels: vec![0, 0, 0, 0, 10, 20, 30, 255] };
        assert_eq!(over_white(&image).map(|r| r.pixels), Some(vec![[255; 3], [10, 20, 30]]));
        assert_eq!(over_white(&rt_render::Image { width: 2, height: 2, pixels: vec![0; 4] }), None);
    }

    #[test]
    fn a_giant_page_is_refused() {
        let a4 = Size::new(Length::mm(210.0), Length::mm(297.0));
        assert!(check_picture(a4, 1200.0 / 72.0).is_err_and(|e| matches!(e, Error::TooLarge(_))));
        assert!(check_picture(a4, 96.0 / 72.0).is_ok());
    }

    #[test]
    #[allow(clippy::panic)]
    fn a_crash_becomes_an_error_and_directories_are_not_read() {
        assert!(guard::<()>(|| panic!("boom")).is_err_and(|e| e.to_string().contains("internal error")));
        assert!(read_file(&std::env::temp_dir()).is_err());
    }
}
