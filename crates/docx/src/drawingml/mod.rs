//! DrawingML shared by every OOXML format: theme, colours and shape geometry.

mod color;
mod geometry;
mod theme;

pub(crate) use color::tint_shade;
pub use color::{fill_color, parse_color};
pub(crate) use geometry::line_of;
pub use geometry::{custom_geometry, preset_of, shape_kind, shape_properties};
pub use theme::Theme;
