use crate::Length;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: Length,
    pub y: Length,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Size {
    pub width: Length,
    pub height: Length,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Insets {
    pub top: Length,
    pub right: Length,
    pub bottom: Length,
    pub left: Length,
}

impl Point {
    pub const fn new(x: Length, y: Length) -> Self {
        Self { x, y }
    }
    pub fn offset(self, by: Self) -> Self {
        Self { x: self.x + by.x, y: self.y + by.y }
    }
}

impl Size {
    pub const fn new(width: Length, height: Length) -> Self {
        Self { width, height }
    }
}

impl Rect {
    pub const fn new(x: Length, y: Length, width: Length, height: Length) -> Self {
        Self { origin: Point { x, y }, size: Size { width, height } }
    }
    pub fn right(&self) -> Length {
        self.origin.x + self.size.width
    }
    pub fn bottom(&self) -> Length {
        self.origin.y + self.size.height
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.origin.x && p.x < self.right() && p.y >= self.origin.y && p.y < self.bottom()
    }
    pub fn intersects(&self, o: &Self) -> bool {
        self.origin.x < o.right() && o.origin.x < self.right() && self.origin.y < o.bottom() && o.origin.y < self.bottom()
    }
    pub fn inset(&self, by: &Insets) -> Self {
        Self::new(
            self.origin.x + by.left,
            self.origin.y + by.top,
            self.size.width - by.left - by.right,
            self.size.height - by.top - by.bottom,
        )
    }
}

impl Insets {
    pub const fn all(v: Length) -> Self {
        Self { top: v, right: v, bottom: v, left: v }
    }
}
