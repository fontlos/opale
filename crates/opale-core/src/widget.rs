//! The retained widget protocol driven by native box constraints and 3-phase events.

use std::any::Any;

use kurbo::{Point, Rect, Size};

use crate::{
    BoxConstraints, UiEvent,
    context::{EventCx, LayoutCx, PaintCx},
};

/// A retained UI element stored inside [`UiTree`](crate::UiTree).
///
/// Widgets implement native constraint-based [`layout`](Widget::layout),
/// [`paint`](Widget::paint), and three-phase [`event`](Widget::event).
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

    /// Handle a routed [`UiEvent`] during capture, target, or bubble phase.
    fn event(&mut self, _cx: &mut EventCx<'_>, _event: &UiEvent) {}

    /// Whether `point` (in logical window coordinates) hits this widget itself.
    ///
    /// Visual and interactive widgets default to `bounds.contains(point)`.
    /// Pure layout containers override this to `false` so empty spacing does
    /// not block hits on underlying siblings in a [`Stack`](crate::Stack).
    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        bounds.contains(point)
    }

    /// Optional clip rectangle (in logical window coordinates) constraining child hit-testing.
    fn clip_rect(&self, _bounds: Rect) -> Option<Rect> {
        None
    }

    /// Whether this widget and its subtree should be painted and participate in hit-testing/focus.
    ///
    /// Returning `false` preserves the widget's layout size and position (similar to CSS
    /// `visibility: hidden`) while skipping painting, pointer hit-testing, and Tab focus.
    fn is_visible(&self) -> bool {
        true
    }

    /// Group opacity multiplier in `0.0..=1.0` applied to this widget and its subtree.
    fn opacity(&self) -> f32 {
        1.0
    }

    /// Whether this widget can receive keyboard focus via clicks or Tab traversal.
    fn focusable(&self) -> bool {
        false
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
