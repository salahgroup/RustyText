//! Layout and painting away from the interface: on a thread natively, a few jobs per frame on the web.

use crate::engine;
use eframe::egui;
use rt_core::Rect;
use rt_document::{Document, Media, MediaId};
use rt_layout::{Engine, Layout, Options};
use rt_render::{Image, Renderer};
use rt_scene::Page;
use std::collections::BTreeMap;
use std::sync::Arc;

pub enum Job {
    Layout { version: u64, document: Box<Document>, options: Options },
    Tile { stamp: u64, page: Arc<Page>, media: BTreeMap<MediaId, Arc<Media>>, scale: f64, area: Rect },
}

pub enum Done {
    Layout { version: u64, layout: Layout },
    Tile { stamp: u64, image: Image },
}

struct Press {
    engine: Engine,
    renderer: Renderer,
}

impl Press {
    fn new() -> Self {
        Self { engine: engine::engine(), renderer: Renderer::default() }
    }

    /// Runs jobs, keeping only the newest layout request of a batch.
    fn work(&mut self, jobs: Vec<Job>, mut out: impl FnMut(Done)) {
        let newest = jobs.iter().rposition(|j| matches!(j, Job::Layout { .. }));
        for (i, job) in jobs.into_iter().enumerate() {
            match job {
                Job::Layout { version, document, options } if Some(i) == newest => {
                    self.engine.options = options;
                    out(Done::Layout { version, layout: self.engine.layout(&document) });
                }
                Job::Layout { .. } => {}
                Job::Tile { stamp, page, media, scale, area } => {
                    out(Done::Tile { stamp, image: self.renderer.region(&page, &media, &self.engine.fonts, scale, area) });
                }
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub struct Worker {
    jobs: std::sync::mpsc::Sender<Job>,
    done: std::sync::mpsc::Receiver<Done>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Worker {
    pub fn new(ctx: egui::Context) -> Self {
        let (jobs, inbox) = std::sync::mpsc::channel::<Job>();
        let (outbox, done) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("typesetter".into()).spawn(move || {
            let mut press = Press::new();
            while let Ok(first) = inbox.recv() {
                let batch = std::iter::once(first).chain(inbox.try_iter()).collect();
                press.work(batch, |result| {
                    // The receiver is gone only while closing.
                    if outbox.send(result).is_ok() {
                        ctx.request_repaint();
                    }
                });
            }
        });
        if let Err(error) = spawned {
            eprintln!("cannot start the layout thread: {error}");
        }
        Self { jobs, done }
    }

    pub fn send(&mut self, job: Job) {
        if self.jobs.send(job).is_err() {
            eprintln!("the layout thread stopped");
        }
    }

    /// Results ready now; waits up to `patience` for the first one.
    pub fn receive(&mut self, patience: std::time::Duration) -> Vec<Done> {
        let first = if patience.is_zero() { None } else { self.done.recv_timeout(patience).ok() };
        first.into_iter().chain(self.done.try_iter()).collect()
    }
}

#[cfg(target_arch = "wasm32")]
pub struct Worker {
    press: Press,
    queue: Vec<Job>,
    ctx: egui::Context,
}

#[cfg(target_arch = "wasm32")]
impl Worker {
    pub fn new(ctx: egui::Context) -> Self {
        Self { press: Press::new(), queue: Vec::new(), ctx }
    }

    pub fn send(&mut self, job: Job) {
        self.queue.push(job);
        self.ctx.request_repaint();
    }

    /// Does a small share of the queue, so that the page stays responsive.
    pub fn receive(&mut self, _patience: std::time::Duration) -> Vec<Done> {
        let take = self.queue.len().min(3);
        let batch: Vec<Job> = self.queue.drain(..take).collect();
        let mut out = Vec::new();
        self.press.work(batch, |d| out.push(d));
        if !self.queue.is_empty() {
            self.ctx.request_repaint();
        }
        out
    }
}
