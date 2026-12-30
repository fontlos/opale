//! 2D alignment value and single-child alignment container widget.

use std::any::Any;

use kurbo::{Point, Rect, Size};

use crate::layout::BoxConstraints;
use crate::widget::{LayoutCx, Widget};

/// Normalized 2D alignment coordinates in `0.0..=1.0` (`0.0` = start, `0.5` = center, `1.0` = end).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Alignment {
    /// Horizontal fraction in `0.0..=1.0`.
    pub x: f64,
    /// Vertical fraction in `0.0..=1.0`.
    pub y: f64,
}

impl Alignment {
    /// Top-left corner `(0.0, 0.0)`.
    pub const TOP_LEFT: Self = Self { x: 0.0, y: 0.0 };
    /// Top-center `(0.5, 0.0)`.
    pub const TOP_CENTER: Self = Self { x: 0.5, y: 0.0 };
    /// Top-right corner `(1.0, 0.0)`.
    pub const TOP_RIGHT: Self = Self { x: 1.0, y: 0.0 };
    /// Center-left `(0.0, 0.5)`.
    pub const CENTER_LEFT: Self = Self { x: 0.0, y: 0.5 };
    /// Center `(0.5, 0.5)`.
    pub const CENTER: Self = Self { x: 0.5, y: 0.5 };
    /// Center-right `(1.0, 0.5)`.
    pub const CENTER_RIGHT: Self = Self { x: 1.0, y: 0.5 };
    /// Bottom-left corner `(0.0, 1.0)`.
    pub const BOTTOM_LEFT: Self = Self { x: 0.0, y: 1.0 };
    /// Bottom-center `(0.5, 1.0)`.
    pub const BOTTOM_CENTER: Self = Self { x: 0.5, y: 1.0 };
    /// Bottom-right corner `(1.0, 1.0)`.
    pub const BOTTOM_RIGHT: Self = Self { x: 1.0, y: 1.0 };

    /// Create an alignment clamped to `0.0..=1.0`.
    pub fn new(x: f64, y: f64) -> Self {
        Self {
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
        }
    }

    /// Compute the top-left origin to place a `child` of size `child` inside `container`.
    pub fn position(self, container: Size, child: Size) -> Point {
        Point::new(
            (container.width - child.width).max(0.0) * self.x,
            (container.height - child.height).max(0.0) * self.y,
        )
    }
}

/// A layout container that positions its child inside available space using [`Alignment`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Align {
    alignment: Alignment,
}

impl Align {
    /// Create an alignment container.
    pub const fn new(alignment: Alignment) -> Self {
        Self { alignment }
    }

    /// Create a centered alignment container.
    pub const fn center() -> Self {
        Self::new(Alignment::CENTER)
    }
}

impl Widget for Align {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = bc.loosen();
        let count = cx.child_count();
        let mut max_child = Size::ZERO;
        for idx in 0..count {
            if let Some(child) = cx.child_at(idx) {
                let size = cx.layout_child(child, child_bc);
                max_child.width = max_child.width.max(size.width);
                max_child.height = max_child.height.max(size.height);
            }
        }

        let container = bc.fill_or(max_child);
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
