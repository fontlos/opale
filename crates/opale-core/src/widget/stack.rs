//! Overlay stacking layout container widget.

use std::any::Any;

use kurbo::{Point, Rect, Size};

use crate::layout::{Alignment, BoxConstraints};
use crate::widget::{LayoutCx, Widget};

/// An overlay layout container that stacks children on top of one another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stack {
    alignment: Alignment,
}

impl Stack {
    /// Create a stack aligned to the top-left corner by default.
    pub const fn new() -> Self {
        Self {
            alignment: Alignment::TOP_LEFT,
        }
    }

    /// Set how smaller children are aligned inside the stack bounds.
    pub const fn align(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }
}

impl Widget for Stack {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = bc.loosen();
        let count = cx.child_count();
        let mut max_size = Size::ZERO;
        for idx in 0..count {
            if let Some(child) = cx.child_at(idx) {
                let size = cx.layout_child(child, child_bc);
                max_size.width = max_size.width.max(size.width);
                max_size.height = max_size.height.max(size.height);
            }
        }

        let container = bc.constrain(max_size);
        for idx in 0..count {
            if let Some(child) = cx.child_at(idx) {
                let size = cx.child_size(child);
                cx.place_child(child, self.alignment.position(container, size));
            }
        }
        container
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}
