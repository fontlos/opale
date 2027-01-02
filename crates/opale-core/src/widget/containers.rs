//! Basic layout container widgets ([`Padding`], [`Alignment`], [`Align`], and [`Stack`]).

use kurbo::{Point, Rect, Size};

use crate::layout::{BoxConstraints, EdgeInsets};
use crate::widget::{LayoutCx, Widget};

/// Edge-insetting layout container widget.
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
}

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
}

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
}
