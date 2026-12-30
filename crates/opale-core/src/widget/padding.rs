//! Edge-insetting layout container widget.

use std::any::Any;

use kurbo::{Point, Rect, Size};

use crate::layout::{BoxConstraints, EdgeInsets};
use crate::widget::{LayoutCx, Widget};

/// A layout container that insets its child by [`EdgeInsets`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Padding {
    insets: EdgeInsets,
}

impl Padding {
    /// Create a padding container with edge insets.
    pub fn new(insets: impl Into<EdgeInsets>) -> Self {
        Self {
            insets: insets.into(),
        }
    }

    /// Uniform padding on all four sides.
    pub fn all(value: f64) -> Self {
        Self::new(EdgeInsets::all(value))
    }

    /// Symmetric horizontal and vertical padding.
    pub fn symmetric(horizontal: f64, vertical: f64) -> Self {
        Self::new(EdgeInsets::symmetric(horizontal, vertical))
    }

    /// The active edge insets.
    pub const fn insets(self) -> EdgeInsets {
        self.insets
    }
}

impl Widget for Padding {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = bc.deflate(self.insets);
        let mut content = Size::ZERO;
        for idx in 0..cx.child_count() {
            if let Some(child) = cx.child_at(idx) {
                let child_size = cx.layout_child(child, child_bc);
                cx.place_child(child, Point::new(self.insets.left, self.insets.top));
                content.width = content.width.max(child_size.width);
                content.height = content.height.max(child_size.height);
            }
        }
        bc.constrain(Size::new(
            content.width + self.insets.horizontal(),
            content.height + self.insets.vertical(),
        ))
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}
