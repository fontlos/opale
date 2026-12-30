//! Fixed-dimension layout container widget.

use std::any::Any;

use kurbo::{Point, Rect, Size};

use crate::layout::BoxConstraints;
use crate::widget::{LayoutCx, Widget};

/// A layout container enforcing an explicit width and/or height on its child.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SizedBox {
    width: Option<f64>,
    height: Option<f64>,
}

impl SizedBox {
    /// Create an unconstrained `SizedBox`.
    pub const fn new() -> Self {
        Self {
            width: None,
            height: None,
        }
    }

    /// Pin both width and height in logical pixels.
    pub fn exact(width: f64, height: f64) -> Self {
        Self::new().width(width).height(height)
    }

    /// Set a fixed logical width.
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        });
        self
    }

    /// Set a fixed logical height.
    pub fn height(mut self, height: f64) -> Self {
        self.height = Some(if height.is_finite() {
            height.max(0.0)
        } else {
            0.0
        });
        self
    }
}

impl Widget for SizedBox {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let min_w = self
            .width
            .map_or(bc.min().width, |w| w.clamp(bc.min().width, bc.max().width));
        let max_w = self
            .width
            .map_or(bc.max().width, |w| w.clamp(bc.min().width, bc.max().width));
        let min_h = self.height.map_or(bc.min().height, |h| {
            h.clamp(bc.min().height, bc.max().height)
        });
        let max_h = self.height.map_or(bc.max().height, |h| {
            h.clamp(bc.min().height, bc.max().height)
        });

        let child_bc = BoxConstraints::new(Size::new(min_w, min_h), Size::new(max_w, max_h));
        let mut content = Size::new(min_w, min_h);
        for idx in 0..cx.child_count() {
            if let Some(child) = cx.child_at(idx) {
                let size = cx.layout_child(child, child_bc);
                cx.place_child(child, Point::ZERO);
                content.width = content.width.max(size.width);
                content.height = content.height.max(size.height);
            }
        }
        bc.constrain(content)
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}
