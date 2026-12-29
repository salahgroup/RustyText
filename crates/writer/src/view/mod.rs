//! The document area: pages in a continuous scroll, zoom, caret and selection.

mod keyboard;
mod menu;
mod mouse;
mod objects;
mod tables;
mod tiles;
pub mod zones;

pub use keyboard::handle as keyboard;

use crate::action::Action;
use crate::i18n::Lang;
use crate::session::Session;
use crate::spelling::Speller;
use crate::theme::palette;
use crate::worker::{Done, Job, Worker};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Shadow, Stroke, Ui, Vec2, pos2, vec2};
use rt_core::{Length, NodeId, Point};
use rt_document::{MarkKind, Position, Range, Story};
use rt_layout::{Layout, Options};
use std::time::Duration;

pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 5.0;
const GAP: f32 = 22.0;
const MARGIN: f32 = 28.0;
/// Screen points per point of the document at 100 %.
pub const UNIT: f32 = 96.0 / 72.0;
/// How long a key waits for its layout, to show both in the same frame.
const PATIENCE: Duration = Duration::from_millis(10);

/// Where the pages are on screen during one frame.
pub(crate) struct Sheet {
    pub pages: Vec<Rect>,
    /// Screen points per point of the document.
    pub k: f32,
    pub visible: Rect,
    /// The whole document area.
    pub area: Rect,
}

impl Sheet {
    pub fn place(&self, page: usize, r: rt_core::Rect) -> Option<Rect> {
        let at = |l: Length| l.to_pt() as f32 * self.k;
        let origin = self.pages.get(page)?.min + vec2(at(r.origin.x), at(r.origin.y));
        Some(Rect::from_min_size(origin, vec2(at(r.size.width), at(r.size.height))))
    }

    /// The page under or nearest to a screen point, and the point on it.
    pub fn locate(&self, at: Pos2) -> Option<(usize, Point)> {
        let distance = |r: &Rect| (r.top() - at.y).max(at.y - r.bottom()).max(0.0);
        let (page, rect) = self.pages.iter().enumerate().min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))?;
        let local = (at - rect.min) / self.k;
        Some((page, Point::new(Length::pt(f64::from(local.x)), Length::pt(f64::from(local.y)))))
    }

    pub fn shown(&self) -> impl Iterator<Item = usize> {
        self.pages.iter().enumerate().filter(|(_, r)| r.intersects(self.visible)).map(|(i, _)| i)
    }
}

pub struct Canvas {
    pub zoom: f32,
    pub fit_width: bool,
    /// Until a zoom is chosen, a page wider than the window is shrunk to it.
    automatic: bool,
    pub layout: Option<Layout>,
    worker: Worker,
    tiles: tiles::Tiles,
    sent: (u64, bool),
    received: u64,
    /// Horizontal place kept while moving up and down.
    pub goal: Option<Length>,
    /// Scroll to the caret at the next frame.
    pub reveal: bool,
    blink_from: f64,
    pub preedit: String,
    pub show_marks: bool,
    /// Set by a jump from the outline or the search.
    pub jump: Option<Position>,
    /// Left edge and width of the first visible page, for the ruler.
    pub page_span: Option<(f32, f32)>,
    /// Page of the caret.
    pub current_page: usize,
    /// A dialog is open: the document leaves the keyboard to it.
    pub blocked: bool,
    /// The picture or frame picked with the mouse.
    pub object: Option<NodeId>,
    drag: Option<mouse::Drag>,
    /// Where the context menu was opened.
    context: menu::Context,
    /// Where each page was drawn at the last frame.
    pages: Vec<Rect>,
    zoom_anchor: Option<(Vec2, Pos2)>,
    offset: Vec2,
    pub spelling: Speller,
}

pub fn canvas_id() -> egui::Id {
    egui::Id::unique("document-canvas")
}

impl Canvas {
    pub fn new(worker: Worker, spelling: Speller) -> Self {
        Self {
            zoom: 1.0,
            fit_width: false,
            automatic: true,
            layout: None,
            worker,
            tiles: tiles::Tiles::default(),
            sent: (0, false),
            received: 0,
            goal: None,
            reveal: false,
            blink_from: 0.0,
            preedit: String::new(),
            show_marks: false,
            jump: None,
            page_span: None,
            current_page: 0,
            blocked: false,
            object: None,
            drag: None,
            context: menu::Context::default(),
            pages: Vec::new(),
            zoom_anchor: None,
            offset: Vec2::ZERO,
            spelling,
        }
    }

    /// Forgets everything about the previous document.
    pub fn reset(&mut self) {
        self.layout = None;
        self.tiles.clear();
        self.spelling.clear();
        (self.sent, self.received, self.goal, self.offset) = ((0, false), 0, None, Vec2::ZERO);
        (self.object, self.drag, self.current_page) = (None, None, 0);
        self.reveal = true;
    }

    /// Whether the pages on screen match the document.
    pub fn idle(&self, session: &Session) -> bool {
        self.received == session.version && self.tiles.waiting == 0 && self.layout.is_some()
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        (self.fit_width, self.automatic) = (false, false);
    }

    pub fn page_count(&self) -> usize {
        self.layout.as_ref().map_or(1, |l| l.pages.len().max(1))
    }

    /// Middle of the caret on screen at a position.
    pub fn screen_of(&self, at: &Position) -> Option<Pos2> {
        let (page, rect) = self.layout.as_ref()?.caret_near(at, self.current_page)?;
        let sheet = Sheet { pages: self.pages.clone(), k: self.zoom * UNIT, visible: Rect::EVERYTHING, area: Rect::EVERYTHING };
        Some(sheet.place(page, rect)?.center())
    }

    /// Where a rectangle of a page is on screen.
    pub fn on_screen(&self, page: usize, rect: rt_core::Rect) -> Option<Rect> {
        let sheet = Sheet { pages: self.pages.clone(), k: self.zoom * UNIT, visible: Rect::EVERYTHING, area: Rect::EVERYTHING };
        sheet.place(page, rect)
    }

    fn sync(&mut self, ctx: &egui::Context, session: &Session) {
        let wanted = (session.version, self.show_marks);
        let mut patience = Duration::ZERO;
        if self.sent != wanted {
            self.sent = wanted;
            let doc = session.doc();
            let options = Options {
                show_marks: self.show_marks,
                show_revisions: true,
                file_name: Some(session.name.clone()),
                now: crate::prefs::now(),
                printing: false,
            };
            self.worker.send(Job::Layout { version: session.version, document: Box::new(doc.clone()), options });
            // A short wait avoids one frame of stale caret after each key.
            patience = PATIENCE;
        }
        for done in self.worker.receive(patience) {
            match done {
                Done::Layout { version, layout } => (self.layout, self.received) = (Some(layout), version),
                Done::Tile { stamp, image } => self.tiles.receive(ctx, stamp, &image),
            }
        }
    }

    pub fn restart_blink(&mut self, ctx: &egui::Context) {
        self.blink_from = ctx.input(|i| i.time);
    }

    fn zoom_with_wheel(&mut self, ui: &Ui, area: Rect) {
        let (delta, pointer) = ui.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
        let Some(pointer) = pointer.filter(|p| area.contains(*p) && delta != 1.0) else { return };
        let before = self.zoom;
        self.set_zoom(self.zoom * delta);
        self.zoom_anchor = Some(((self.offset + (pointer - area.min)) / before, pointer));
    }

    /// Draws the document and handles the mouse; returns what the context menu asked for.
    pub fn show(&mut self, ui: &mut Ui, session: &mut Session, lang: Lang) -> Vec<Action> {
        self.sync(ui.ctx(), session);
        let p = palette(ui.ctx());
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0, p.canvas);
        let mut actions = Vec::new();
        let Some(layout) = self.layout.clone() else {
            ui.centered_and_justified(|ui| ui.spinner());
            return actions;
        };
        self.zoom_with_wheel(ui, area);
        let size = |p: &rt_scene::Page| vec2(p.size.width.to_pt() as f32, p.size.height.to_pt() as f32);
        let widest = layout.pages.iter().map(|p| size(p).x).fold(1.0, f32::max);
        if self.fit_width || self.automatic {
            let fitted = (area.width() - 2.0 * MARGIN) / (widest * UNIT);
            let largest = if self.fit_width { MAX_ZOOM } else { 1.0 };
            self.zoom = fitted.clamp(MIN_ZOOM, largest);
        }
        let k = self.zoom * UNIT;
        let height = layout.pages.iter().map(|p| size(p).y * k + GAP).sum::<f32>() + 2.0 * MARGIN - GAP;
        let content = vec2((widest * k + 2.0 * MARGIN).max(area.width()), height);
        let mut scroll = egui::ScrollArea::both().id_salt("pages").auto_shrink(false);
        if let Some((doc_point, pointer)) = self.zoom_anchor.take() {
            scroll = scroll.scroll_offset((doc_point * self.zoom - (pointer - area.min)).max(Vec2::ZERO));
        }
        let output = scroll.show_viewport(ui, |ui, viewport| {
            ui.set_min_size(content);
            let origin = ui.min_rect().min;
            let mut top = origin.y + MARGIN;
            let pages = layout
                .pages
                .iter()
                .map(|p| {
                    let size = size(p) * k;
                    let rect = Rect::from_min_size(pos2(origin.x + (content.x - size.x) / 2.0, top), size);
                    top += size.y + GAP;
                    rect
                })
                .collect();
            let visible = Rect::from_min_size(origin + viewport.min.to_vec2(), viewport.size());
            let sheet = Sheet { pages, k, visible, area };
            self.pages.clone_from(&sheet.pages);
            self.paint_pages(ui, session, &layout, &sheet);
            self.paint_marks(ui, session, &layout, &sheet, lang);
            actions = self.mouse(ui, session, &layout, &sheet, lang);
            self.follow(ui, session, &layout, &sheet);
        });
        self.offset = output.state.clamped_offset();
        actions
    }

    fn paint_pages(&mut self, ui: &Ui, session: &Session, layout: &Layout, sheet: &Sheet) {
        let p = palette(ui.ctx());
        let scale = f64::from(sheet.k * ui.ctx().pixels_per_point());
        self.tiles.begin_frame();
        self.page_span = None;
        for (index, (page, &rect)) in layout.pages.iter().zip(&sheet.pages).enumerate() {
            if !rect.expand(20.0).intersects(sheet.visible) {
                continue;
            }
            self.page_span.get_or_insert((rect.left(), rect.width()));
            let shadow = Shadow { offset: [0, 3], blur: 14, spread: 0, color: p.shadow };
            ui.painter().add(shadow.as_shape(rect, CornerRadius::same(2)));
            ui.painter().rect_filled(rect, 0, Color32::WHITE);
            let visible = sheet.visible.expand(200.0);
            let request = tiles::Request { index, page, media: &session.doc().media, scale, on_screen: rect, visible };
            self.tiles.show(ui.painter(), &mut self.worker, request);
        }
    }

    fn paint_selection(&self, ui: &Ui, session: &Session, layout: &Layout, sheet: &Sheet) {
        let fill = Color32::from_rgba_unmultiplied(51, 100, 230, 62);
        if let Some(cells) = tables::selected_cells(session) {
            for page in sheet.shown() {
                for rect in tables::cell_rects(layout, page, &cells).into_iter().filter_map(|r| sheet.place(page, r)) {
                    ui.painter().rect_filled(rect, 0, fill);
                }
            }
            return;
        }
        for page in sheet.shown() {
            for rect in layout.selection_on(session.range(), page).into_iter().filter_map(|r| sheet.place(page, r)) {
                ui.painter().rect_filled(rect, 0, fill);
            }
        }
    }

    fn paint_comments(&self, ui: &Ui, session: &Session, layout: &Layout, sheet: &Sheet) {
        let doc = session.doc();
        if doc.comments.is_empty() {
            return;
        }
        for page in sheet.shown() {
            for area in layout.text_areas(page).into_iter().filter(|a| a.story == Story::Body) {
                let here = Position { story: area.story, path: area.path, offset: 0 };
                let Some(paragraph) = doc.paragraph(&here) else { continue };
                for mark in paragraph.marks.iter().filter(|m| matches!(m.kind, MarkKind::Comment(_))) {
                    let range = Range {
                        anchor: Position { offset: mark.range.start, ..here.clone() },
                        head: Position { offset: mark.range.end, ..here.clone() },
                    };
                    for rect in layout.selection_on(&range, page).into_iter().filter_map(|r| sheet.place(page, r)) {
                        ui.painter().rect_filled(rect, 0, Color32::from_rgba_unmultiplied(255, 196, 0, 55));
                    }
                }
            }
        }
    }

    fn paint_marks(&mut self, ui: &Ui, session: &Session, layout: &Layout, sheet: &Sheet, lang: Lang) {
        let painter = ui.painter();
        self.paint_comments(ui, session, layout, sheet);
        for (page, rect) in self.spelling.marks(ui.ctx(), session, layout, sheet.shown()) {
            if let Some(rect) = sheet.place(page, rect).filter(|r| r.intersects(sheet.visible)) {
                let points = (0..=(rect.width() / 2.5) as usize)
                    .map(|i| pos2(rect.left() + i as f32 * 2.5, rect.bottom() - if i % 2 == 0 { 0.0 } else { 2.2 }));
                painter.add(egui::Shape::line(points.collect(), Stroke::new(1.0, Color32::from_rgb(0xd9, 0x30, 0x25))));
            }
        }
        zones::paint(ui, session, layout, sheet, lang);
        if self.object.is_none() {
            self.paint_selection(ui, session, layout, sheet);
        }
        self.paint_object(ui, layout, sheet);
        self.paint_caret(ui, session, layout, sheet, lang);
    }

    fn paint_caret(&mut self, ui: &Ui, session: &Session, layout: &Layout, sheet: &Sheet, lang: Lang) {
        if self.object.is_some() {
            return;
        }
        let Some((page, rect)) = layout.caret_near(&session.range().head, self.current_page) else { return };
        self.current_page = page;
        let Some(caret) = sheet.place(page, rect) else { return };
        let painter = ui.painter();
        if is_blank(session.doc()) && self.preedit.is_empty() && session.range().head.story == Story::Body {
            let font = FontId::proportional(caret.height() * 0.78);
            let hint = lang.pick("Commencez à écrire…", "Start writing…");
            painter.text(caret.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, hint, font, Color32::from_gray(140));
        }
        if !self.preedit.is_empty() {
            let font = FontId::proportional(caret.height() * 0.8);
            let galley = painter.layout_no_wrap(self.preedit.clone(), font, Color32::BLACK);
            let box_ = Rect::from_min_size(caret.min, galley.size());
            painter.rect_filled(box_, 2, Color32::from_rgb(255, 250, 225));
            painter.hline(box_.x_range(), box_.bottom(), Stroke::new(1.5, Color32::BLACK));
            painter.galley(box_.min, galley, Color32::BLACK);
        }
        if !ui.memory(|m| m.has_focus(canvas_id())) {
            return;
        }
        let since = ui.input(|i| i.time) - self.blink_from;
        if since.rem_euclid(1.06) < 0.53 {
            let line = Rect::from_min_size(caret.min, vec2((1.4 * self.zoom).clamp(1.5, 3.0), caret.height()));
            painter.rect_filled(line, 0, Color32::from_rgb(20, 30, 80));
        }
        ui.ctx().request_repaint_after(Duration::from_secs_f64(0.53 - since.rem_euclid(0.53)));
        ui.ctx().output_mut(|o| {
            let cursor_rect = Rect::from_min_size(caret.min, vec2(1.0, caret.height()));
            o.ime = Some(egui::output::IMEOutput {
                purpose: Default::default(),
                rect: sheet.pages.get(page).copied().unwrap_or(sheet.visible),
                cursor_rect,
                should_interrupt_composition: false,
            });
        });
    }

    fn follow(&mut self, ui: &mut Ui, session: &mut Session, layout: &Layout, sheet: &Sheet) {
        let jump = self.jump.take();
        if let Some(at) = &jump {
            session.caret_at(at.clone());
        }
        // Waits for the layout of the last change before scrolling to the caret.
        if (!self.reveal && jump.is_none()) || self.received != session.version {
            return;
        }
        if let Some((page, rect)) = layout.caret_near(&session.range().head, self.current_page)
            && let Some(caret) = sheet.place(page, rect)
        {
            self.current_page = page;
            let margin = vec2(30.0, if jump.is_some() { 160.0 } else { 40.0 });
            ui.scroll_to_rect(caret.expand2(margin), None);
            self.reveal = false;
        }
    }
}

/// A single empty paragraph: the page invites to write.
fn is_blank(doc: &rt_document::Document) -> bool {
    let first = doc.sections.first().and_then(|s| s.blocks.first()).and_then(|b| b.as_paragraph());
    doc.sections.len() == 1 && doc.sections[0].blocks.len() == 1 && first.is_some_and(|p| p.text.is_empty())
}

/// Address of the link under a position.
pub fn link_at(session: &Session, at: &Position) -> Option<String> {
    let p = session.doc().paragraph(at)?;
    p.marks.iter().find_map(|m| match &m.kind {
        MarkKind::Link { url, .. } if m.range.start <= at.offset && at.offset <= m.range.end => Some(url.clone()),
        _ => None,
    })
}
