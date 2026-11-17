//! Bounds-clipping container widget.

use std::any::Any;

use kurbo::{Point, Rect};

use crate::Widget;

/// A container that clips both painting and pointer hit-testing to its laid-out bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clip;

impl Clip {
    /// Create a bounds-clipping container.
    pub const fn new() -> Self {
        Self
    }
}

impl Widget for Clip {
    fn clip_rect(&self, bounds: Rect) -> Option<Rect> {
        Some(bounds)
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}
