//! `--measure`: times the real program — start, typing and scrolling in a long document, memory — then quits.

use crate::app::App;
use crate::session::Session;
use eframe::egui::{self, Event, MouseWheelUnit, vec2};
use rt_document::{Block, Document, Paragraph};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PAGES: usize = 400;
/// Paragraphs under each heading, about a page of them.
const PARAGRAPHS: usize = 11;
const KEYS: usize = 60;
const SCROLLS: usize = 240;

/// A report of `pages` pages or a little more: headings and paragraphs of ordinary length.
pub fn long_document(pages: usize) -> Document {
    const SENTENCE: &str = "Les équipes ont tenu leurs engagements tout en améliorant la qualité perçue par les clients. ";
    let mut doc = Document::new();
    let mut blocks = Vec::new();
    for page in 0..pages {
        blocks.push(Arc::new(Block::Paragraph(Paragraph::styled(&format!("Chapitre {}", page + 1), "Heading1"))));
        for i in 0..PARAGRAPHS {
            blocks.push(Arc::new(Block::Paragraph(Paragraph::new(&SENTENCE.repeat(3 + i % 2)))));
        }
    }
    if let Some(section) = doc.sections.first_mut() {
        section.blocks = blocks;
    }
    doc
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Start,
    Open,
    Type,
    Scroll,
    Done,
}

pub struct Measure {
    started: Instant,
    phase: Phase,
    since: Instant,
    /// Input to give at the next frame.
    send: Option<Event>,
    keys: Vec<Duration>,
    frames: Vec<Duration>,
    scrolled: usize,
    last: Instant,
    pending: bool,
}

/// Resident memory in megabytes, from the system.
fn memory(field: &str) -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with(field))?;
    Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? / 1024)
}

fn milliseconds(times: &mut [Duration]) -> (f64, f64, f64) {
    times.sort_unstable();
    let at = |share: usize| times.get((times.len().saturating_sub(1)) * share / 100).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    (at(50), at(95), at(100))
}

impl Measure {
    pub fn new(started: Instant) -> Self {
        Self {
            started,
            phase: Phase::Start,
            since: started,
            send: None,
            keys: Vec::new(),
            frames: Vec::new(),
            scrolled: 0,
            last: started,
            pending: false,
        }
    }

    pub fn input(&mut self, input: &mut egui::RawInput) {
        input.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone));
        if self.phase == Phase::Scroll {
            input.events.push(Event::PointerMoved(egui::pos2(500.0, 400.0)));
        }
        if let Some(event) = self.send.take() {
            // The clock of a key starts when the application receives it.
            self.since = Instant::now();
            self.pending = true;
            input.events.push(event);
        }
    }

    pub fn tick(&mut self, app: &mut App, ctx: &egui::Context) {
        ctx.request_repaint();
        let now = Instant::now();
        let ready = app.canvas.idle(&app.session);
        match self.phase {
            Phase::Start if ready => {
                println!("start: usable after {:.0} ms", self.started.elapsed().as_secs_f64() * 1000.0);
                println!("start: memory {} MB", memory("VmRSS:").unwrap_or(0));
                app.set_session(Session::new(long_document(PAGES), "Mesure".into()));
                (self.phase, self.since) = (Phase::Open, Instant::now());
            }
            Phase::Open if ready => {
                println!(
                    "open: {} pages laid out and shown in {:.0} ms",
                    app.canvas.page_count(),
                    self.since.elapsed().as_secs_f64() * 1000.0
                );
                println!("open: memory {} MB", memory("VmRSS:").unwrap_or(0));
                // Typing in the middle of the document.
                let middle = rt_document::Position::body(PAGES / 2 * (PARAGRAPHS + 1) + 1, 0);
                app.session.caret_at(middle);
                app.canvas.reveal = true;
                (self.phase, self.since) = (Phase::Type, Instant::now());
            }
            // This frame follows the one that drew the key, which has been presented by now.
            Phase::Type if self.pending && ready => {
                self.keys.push(now - self.since);
                self.pending = false;
            }
            Phase::Type if !self.pending && self.send.is_none() && ready => {
                if self.keys.len() < KEYS {
                    let letter = if self.keys.len() % 6 == 5 { " " } else { "a" };
                    self.send = Some(Event::Text(letter.into()));
                } else {
                    let (median, high, max) = milliseconds(&mut self.keys);
                    println!("typing: median {median:.1} ms, 95th {high:.1} ms, worst {max:.1} ms from key to screen");
                    self.phase = Phase::Scroll;
                }
            }
            Phase::Scroll => {
                if self.scrolled > 0 {
                    self.frames.push(now - self.last);
                }
                if self.scrolled < SCROLLS {
                    self.scrolled += 1;
                    self.send = Some(Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0.0, -60.0),
                        modifiers: Default::default(),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                    });
                } else {
                    let (median, high, max) = milliseconds(&mut self.frames);
                    println!(
                        "scrolling: frames median {median:.1} ms, 95th {high:.1} ms, worst {max:.1} ms (page {})",
                        app.canvas.current_page + 1
                    );
                    println!("memory: {} MB now, {} MB at most", memory("VmRSS:").unwrap_or(0), memory("VmHWM:").unwrap_or(0));
                    self.phase = Phase::Done;
                    app.allow_close = true;
                    app.session.mark_saved(app.session.version);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            _ => {}
        }
        self.last = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_long_document_has_the_asked_length() {
        let pages = crate::engine::engine().layout(&long_document(20)).pages.len();
        assert!((20..=26).contains(&pages), "{pages} pages");
    }
}
