use crate::{Block, Border, MediaId};
use rt_core::{Color, Insets, Length, NodeId, Size};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A picture, shape or text frame, in the line or floating.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Drawing {
    pub id: NodeId,
    pub kind: DrawingKind,
    pub size: Size,
    pub anchor: Anchor,
    /// Clockwise, in degrees.
    pub rotation: f64,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub border: Option<Border>,
    pub name: String,
    /// Text for people who cannot see the picture.
    pub description: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum DrawingKind {
    Image { media: MediaId, crop: Crop, opacity: f64 },
    Shape(Shape),
    TextFrame { blocks: Vec<Arc<Block>>, padding: Insets, fill: Option<Color> },
    Group(Vec<(rt_core::Point, Drawing)>),
}

/// Share removed on each side, from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Crop {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Shape {
    pub kind: ShapeKind,
    pub fill: Option<Color>,
    pub blocks: Vec<Arc<Block>>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum ShapeKind {
    Rectangle,
    RoundedRectangle {
        radius: f64,
    },
    Ellipse,
    Line,
    Arrow,
    Triangle,
    /// SVG path in a unit square.
    Path(String),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Anchor {
    /// Sits on the line like a character.
    Inline,
    Floating {
        horizontal: (HorizontalFrom, HorizontalAlign),
        vertical: (VerticalFrom, VerticalAlign),
        wrap: Wrap,
        /// Gap kept between the drawing and the text around it.
        distance: Insets,
        behind_text: bool,
        z: i32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum HorizontalFrom {
    Page,
    Margin,
    Column,
    Character,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum VerticalFrom {
    Page,
    Margin,
    Paragraph,
    Line,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum HorizontalAlign {
    Offset(Length),
    Left,
    Center,
    Right,
    Inside,
    Outside,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum VerticalAlign {
    Offset(Length),
    Top,
    Center,
    Bottom,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Wrap {
    /** Text goes on under or over it. */
    None,
    Square,
    Tight,
    TopAndBottom,
}
