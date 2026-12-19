//! Bounds-clipping container widget.

use std::any::Any;

use kurbo::{Point, Rect, Size};

use crate::Widget;
use crate::layout::BoxConstraints;
use crate::widget::LayoutCx;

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
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let mut max_size = Size::ZERO;
        for child in cx.children() {
            let size = cx.layout_child(child, bc);
            cx.place_child(child, Point::ZERO);
            max_size.width = max_size.width.max(size.width);
            max_size.height = max_size.height.max(size.height);
        }
        bc.constrain(max_size)
    }

    fn clip_rect(&self, bounds: Rect) -> Option<Rect> {
        Some(bounds)
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn forwards_flex(&self) -> bool {
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}
