//! The retained [`Widget`] protocol, lifecycle contexts, and built-in primitive widgets.

pub(crate) mod containers;
pub(crate) mod flex;
mod layer;
mod wrap;

#[cfg(test)]
mod tests;

use std::any::Any;

use kurbo::{Point, Rect, Size, Vec2};
use opale_platform::command::CursorIcon;
use opale_scene::ClipShape;

pub use crate::context::{EventCx, LayoutCx, PaintCx};
pub use containers::{Align, Padding, Stack};
pub use flex::{Expanded, Flex};
pub use layer::{Clip, Disabled, Opacity, Visibility};
pub use wrap::Wrap;

use crate::UiEvent;
use crate::layout::{BoxConstraints, EdgeInsets};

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
        for idx in 0..cx.child_count() {
            if let Some(child) = cx.child_at(idx) {
                let size = cx.layout_child(child, child_bc);
                cx.place_child(child, Point::ZERO);
                max_size.width = max_size.width.max(size.width);
                max_size.height = max_size.height.max(size.height);
            }
        }
        bc.constrain(max_size)
    }

    /// Record drawing operations for this widget into the scene before children are painted.
    fn paint(&mut self, _cx: &mut PaintCx<'_>) {}

    /// Record optional overlay drawing operations (such as scrollbars or focus rings)
    /// into the scene after all children have been painted and child clipping has popped.
    fn paint_overlay(&mut self, _cx: &mut PaintCx<'_>) {}

    /// Optional logical translation applied to all children during both world-origin
    /// hit-testing and painting (for example `-scroll_offset` on a scroll viewport).
    ///
    /// Updating this offset only requires [`DirtyFlags::TRANSFORM`](crate::tree::DirtyFlags::TRANSFORM),
    /// skipping subtree layout and reusing cached child [`SceneFragment`](opale_scene::SceneFragment)s.
    fn child_offset(&self) -> Vec2 {
        Vec2::ZERO
    }

    /// Handle a routed [`UiEvent`] during capture, target, or bubble phase.
    fn event(&mut self, _cx: &mut EventCx<'_>, _event: &UiEvent) {}

    /// Whether `point` (in logical window coordinates) hits this widget itself.
    ///
    /// Visual and interactive widgets default to `bounds.contains(point)`.
    /// Pure layout containers override this to `false` so empty spacing does
    /// not block hits on underlying siblings in a [`Stack`].
    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        bounds.contains(point)
    }

    /// Optional clipping shape (in the coordinate space of `bounds`) constraining
    /// both child painting and pointer hit-testing.
    fn clip_shape(&self, _bounds: Rect) -> Option<ClipShape> {
        None
    }

    /// Optional outward visual bleed beyond this widget's layout bounds in logical
    /// pixels (for example outer box shadows or exterior focus rings).
    ///
    /// Used by [`UiTree`](crate::UiTree) for sound viewport culling and dirty-region
    /// damage computation. Defaults to [`EdgeInsets::ZERO`].
    fn visual_overflow(&self) -> EdgeInsets {
        EdgeInsets::ZERO
    }

    /// Whether this widget and its subtree should be painted and participate in hit-testing/focus.
    ///
    /// Returning `false` preserves the widget's layout size and position (similar to CSS
    /// `visibility: hidden`) while skipping painting, pointer hit-testing, and Tab focus.
    fn is_visible(&self) -> bool {
        true
    }

    /// Whether this widget and its subtree are disabled for pointer hit-testing,
    /// keyboard focus, and input routing while remaining painted in place.
    fn is_disabled(&self) -> bool {
        false
    }

    /// Group opacity multiplier in `0.0..=1.0` applied to this widget and its subtree.
    fn opacity(&self) -> f32 {
        1.0
    }

    /// Whether this widget can receive keyboard focus via clicks or Tab traversal.
    fn focusable(&self) -> bool {
        false
    }

    /// Optional mouse cursor icon displayed while the primary pointer hovers this widget.
    ///
    /// [`UiTree`](crate::UiTree) resolves cursors bottom-up along the hovered path so
    /// leaving a nested child restores its parent's cursor automatically.
    fn cursor(&self) -> Option<CursorIcon> {
        None
    }

    /// Optional flex grow factor consumed by parent [`Flex`] containers.
    fn flex_factor(&self) -> f64 {
        0.0
    }

    /// Whether this widget is a layout-transparent single-child wrapper whose
    /// [`flex_factor`](Self::flex_factor) should be forwarded from its child
    /// (for example [`Opacity`], [`Visibility`], or [`Clip`]).
    fn forwards_flex(&self) -> bool {
        false
    }

    /// Optional mutable downcast hook for reactive property patching.
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        None
    }
}
