//! Solid or rounded rectangle widget.

use std::any::Any;

use kurbo::{Point, RoundedRect, Size};
use opale_scene::Color;

use crate::layout::BoxConstraints;
use crate::widget::{LayoutCx, PaintCx, Widget};

/// A solid or rounded rectangle leaf/container widget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rectangle {
    color: Color,
    corner_radius: f64,
    preferred_size: Option<Size>,
}

impl Rectangle {
    /// Create a rectangle filled with `color` and sharp corners.
    pub const fn new(color: Color) -> Self {
        Self {
            color,
            corner_radius: 0.0,
            preferred_size: None,
        }
    }

    /// Set the corner radius in logical pixels (negative values clamp to zero).
    pub fn rounded(mut self, radius: f64) -> Self {
        self.corner_radius = if radius.is_finite() {
            radius.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// Set an explicit preferred logical size (clamped into parent constraints).
    pub fn size(mut self, width: f64, height: f64) -> Self {
        let w = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        let h = if height.is_finite() {
            height.max(0.0)
        } else {
            0.0
        };
        self.preferred_size = Some(Size::new(w, h));
        self
    }

    /// Update the fill color in place.
    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    /// The fill color.
    pub const fn color(self) -> Color {
        self.color
    }

    /// The corner radius in logical pixels.
    pub const fn corner_radius(self) -> f64 {
        self.corner_radius
    }
}

impl Widget for Rectangle {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let size = match self.preferred_size {
            Some(preferred) => bc.constrain(preferred),
            None => bc.fill_or(Size::ZERO),
        };
        let child_bc = BoxConstraints::loose(size);
        for child in cx.children() {
            cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
        }
        size
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        if self.corner_radius > 0.0 {
            let rounded = RoundedRect::new(
                bounds.x0,
                bounds.y0,
                bounds.x1,
                bounds.y1,
                self.corner_radius,
            );
            cx.scene().fill_rounded_rect(rounded, self.color);
        } else {
            cx.scene().fill_rect(bounds, self.color);
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}
