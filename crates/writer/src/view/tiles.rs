//! Page textures. A page is cut into tiles so that high zoom stays sharp without huge textures.

use crate::worker::{Job, Worker};
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, pos2, vec2};
use rt_core::{Length, Point, Rect as PageRect, Size};
use rt_document::{Media, MediaId};
use rt_render::Image;
use rt_scene::Page;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

pub const TILE: u32 = 1024;
/// Textures kept before those of pages out of sight are dropped.
const KEPT: usize = 40;

/// What a texture shows, or will show.
#[derive(Clone)]
struct Content {
    page: Arc<Page>,
    scale: f64,
}

impl Content {
    fn same(&self, page: &Arc<Page>, scale: f64) -> bool {
        self.scale == scale && Arc::ptr_eq(&self.page, page)
    }
}

#[derive(Default)]
struct Tile {
    /// The painting in progress and its stamp. Only one at a time, so that fast typing cannot starve the screen.
    asked: Option<(u64, Content)>,
    /// The last picture received, shown until the next one arrives.
    shown: Option<(TextureHandle, Content)>,
    seen: u64,
}

#[derive(Default)]
pub struct Tiles {
    map: HashMap<(usize, u32, u32), Tile>,
    next: u64,
    frame: u64,
    pub waiting: usize,
}

fn to_texture(ctx: &egui::Context, image: &Image) -> Option<TextureHandle> {
    let size = [image.width as usize, image.height as usize];
    if size.contains(&0) || image.pixels.len() != size[0] * size[1] * 4 {
        return None;
    }
    let pixels = image.pixels.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a));
    let image = ColorImage::new(size, pixels.collect());
    Some(ctx.load_texture("tile", image, TextureOptions::LINEAR))
}

pub struct Request<'a> {
    pub index: usize,
    pub page: &'a Arc<Page>,
    pub media: &'a BTreeMap<MediaId, Arc<Media>>,
    /// Pixels per point of the document.
    pub scale: f64,
    /// Where the whole page is on screen, and the part that can be seen.
    pub on_screen: Rect,
    pub visible: Rect,
}

impl Tiles {
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        self.waiting = 0;
    }

    pub fn receive(&mut self, ctx: &egui::Context, stamp: u64, image: &Image) {
        let asked = |t: &&mut Tile| t.asked.as_ref().is_some_and(|a| a.0 == stamp);
        if let Some(tile) = self.map.values_mut().find(asked) {
            let content = tile.asked.take().map(|a| a.1);
            tile.shown = to_texture(ctx, image).zip(content);
        }
    }

    /// Paints the visible tiles of a page and asks for those that are missing or out of date.
    pub fn show(&mut self, painter: &egui::Painter, worker: &mut Worker, request: Request<'_>) {
        let Request { index, page, media, scale, on_screen, visible } = request;
        let width_pt = page.size.width.to_pt() as f32;
        let full = vec2((page.size.width.to_pt() * scale) as f32, (page.size.height.to_pt() * scale) as f32);
        let per_point = on_screen.width() / width_pt.max(1.0);
        let step = TILE as f32 / scale as f32 * per_point;
        let columns = (full.x / TILE as f32).ceil() as u32;
        let rows = (full.y / TILE as f32).ceil() as u32;
        for y in 0..rows.min(64) {
            for x in 0..columns.min(64) {
                let corner = vec2(x as f32, y as f32);
                let rect = Rect::from_min_size(on_screen.min + corner * step, vec2(step, step)).intersect(on_screen);
                if !rect.intersects(visible) {
                    continue;
                }
                let tile = self.map.entry((index, x, y)).or_default();
                tile.seen = self.frame;
                let current = tile.shown.as_ref().is_some_and(|(_, c)| c.same(page, scale));
                self.waiting += usize::from(!current);
                if !current && tile.asked.is_none() {
                    self.next += 1;
                    tile.asked = Some((self.next, Content { page: page.clone(), scale }));
                    let unit = |pixels: u32| Length::pt(f64::from(pixels) / scale);
                    let at = Point::new(unit(x * TILE), unit(y * TILE));
                    let size = Size::new(unit(TILE).min(page.size.width - at.x), unit(TILE).min(page.size.height - at.y));
                    let area = PageRect { origin: at, size };
                    worker.send(Job::Tile { stamp: self.next, page: page.clone(), media: media.clone(), scale, area });
                }
                if let Some((texture, content)) = &tile.shown {
                    // A picture made at another zoom keeps its place on the page, stretched.
                    let k = per_point / content.scale as f32;
                    let at = on_screen.min + corner * (TILE as f32 * k);
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    let area = Rect::from_min_size(at, texture.resolution_vec2() * k);
                    painter.with_clip_rect(on_screen.intersect(visible)).image(texture.id(), area, uv, Color32::WHITE);
                }
            }
        }
        if self.map.len() > KEPT {
            let frame = self.frame;
            self.map.retain(|_, t| t.seen + 1 >= frame);
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }
}
