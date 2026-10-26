//! The retained widget protocol driven by native box constraints.

use std::any::Any;

use kurbo::{Point, Size};

use crate::{
    BoxConstraints, Event, EventResponse,
    context::{EventCx, LayoutCx, PaintCx},
};

/// A retained UI element stored inside [`UiTree`](crate::UiTree).
///
/// Widgets implement native constraint-based [`layout`](Widget::layout),
/// [`paint`](Widget::paint), and [`event`](Widget::event). All methods are
/// object-safe so `UiTree` can store `Box<dyn Widget>` uniformly.
pub trait Widget {
    /// Compute this widget's size under `bc`, laying out and placing any children.
    ///
    /// The default implementation lays out children with `bc.loosen()` at
    /// `Point::ZERO` and returns the bounding size clamped by `bc`.
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = bc.loosen();
        let mut max_size = Size::ZERO;
        for child in cx.children() {
            let size = cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
            max_size.width = max_size.width.max(size.width);
            max_size.height = max_size.height.max(size.height);
        }
        bc.constrain(max_size)
    }

    /// Record drawing operations for this widget into the scene.
    fn paint(&mut self, _cx: &mut PaintCx<'_>) {}

    /// Handle an input event.
    fn event(&mut self, _cx: &mut EventCx<'_>, _event: &Event) -> EventResponse {
        EventResponse::ignored()
    }

    /// Optional flex grow factor consumed by parent [`Flex`](crate::Flex) containers.
    fn flex_factor(&self) -> f64 {
        0.0
    }

    /// Optional mutable downcast hook for reactive property patching.
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        None
    }
}
