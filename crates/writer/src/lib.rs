//! RustyText: the word processor people see.

pub mod action;
pub mod app;
mod autocorrect;
mod clipboard;
pub mod dialogs;
mod engine;
mod files;
pub mod i18n;
#[cfg(not(target_arch = "wasm32"))]
mod measure;
mod picture;
mod prefs;
mod recovery;
pub mod session;
#[cfg(not(target_arch = "wasm32"))]
mod shots;
pub mod spelling;
pub mod templates;
pub mod text;
pub mod theme;
mod ui;
pub mod view;
mod widgets;
mod worker;

pub use app::{App, Setup};
