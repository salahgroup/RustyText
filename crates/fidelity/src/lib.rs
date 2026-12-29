//! Measures how close a rendering is to the one LibreOffice gives for the same document.

pub mod baseline;
pub mod compare;
pub mod corpus;
pub mod engine;
pub mod extract;
pub mod reference;
pub mod report;
pub mod run;
pub mod score;
#[cfg(target_os = "linux")]
pub mod speed;
pub mod tool;
