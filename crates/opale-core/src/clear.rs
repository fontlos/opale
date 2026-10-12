//! A solid-color root widget.

use crate::{
    Color, Constraints, Size, Widget,
    context::{LayoutCx, PaintCx},
};

/// A widget that fills its bounds with one color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clear {
    color: Color,
}

impl Clear {
    /// Create a clear widget with the given color.
    pub fn new(color: Color) -> Self {
        Self { color }
    }

    /// The fill color.
    pub fn color(&self) -> Color {
        self.color
    }
}

impl Widget for Clear {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        constraints.max()
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        cx.scene().fill_rect(bounds, self.color);
    }
}
