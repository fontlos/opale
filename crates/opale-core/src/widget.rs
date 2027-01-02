//! The retained [`Widget`] protocol, lifecycle contexts, and built-in primitive widgets.

pub(crate) mod align;
mod clip;
pub(crate) mod flex;
mod layer;
mod padding;
mod stack;
mod wrap;

#[cfg(test)]
mod tests;

use std::any::Any;

use kurbo::{Point, Rect, Size, Vec2};
use opale_platform::command::CursorIcon;
use opale_scene::ClipShape;

pub use crate::context::{EventCx, LayoutCx, PaintCx};
pub use align::Align;
pub use clip::Clip;
pub use flex::{Expanded, Flex};
pub use layer::{Disabled, Opacity, Visibility};
pub use padding::Padding;
pub use stack::Stack;
pub use wrap::Wrap;

use crate::UiEvent;
use crate::layout::BoxConstraints;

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

#[cfg(test)]
pub(crate) mod test_widgets {
    use kurbo::{Point, Rect, RoundedRect, Size};
    use opale_scene::Color;

    use crate::layout::BoxConstraints;
    use crate::widget::{LayoutCx, PaintCx, Widget};

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct TestRect {
        color: Color,
        corner_radius: f64,
        preferred_size: Option<Size>,
    }

    impl TestRect {
        pub(crate) const fn new(color: Color) -> Self {
            Self {
                color,
                corner_radius: 0.0,
                preferred_size: None,
            }
        }

        pub(crate) fn rounded(mut self, radius: f64) -> Self {
            self.corner_radius = radius.max(0.0);
            self
        }

        pub(crate) fn size(mut self, width: f64, height: f64) -> Self {
            self.preferred_size = Some(Size::new(width.max(0.0), height.max(0.0)));
            self
        }
    }

    impl Widget for TestRect {
        fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            let size = match self.preferred_size {
                Some(preferred) => bc.constrain(preferred),
                None => bc.fill_or(Size::ZERO),
            };
            let child_bc = BoxConstraints::loose(size);
            for idx in 0..cx.child_count() {
                if let Some(child) = cx.child_at(idx) {
                    cx.layout_child(child, child_bc);
                    cx.place_child(child, Point::ZERO);
                }
            }
            size
        }

        fn paint(&mut self, cx: &mut PaintCx<'_>) {
            let bounds = cx.bounds();
            if self.corner_radius > 0.0 {
                cx.scene().fill_rounded_rect(
                    RoundedRect::from_rect(bounds, self.corner_radius),
                    self.color,
                );
            } else {
                cx.scene().fill_rect(bounds, self.color);
            }
        }
    }

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct TestSizedBox {
        width: f64,
        height: f64,
    }

    impl TestSizedBox {
        pub(crate) fn exact(width: f64, height: f64) -> Self {
            Self {
                width: width.max(0.0),
                height: height.max(0.0),
            }
        }
    }

    impl Widget for TestSizedBox {
        fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            let w = self.width.clamp(bc.min().width, bc.max().width);
            let h = self.height.clamp(bc.min().height, bc.max().height);
            let child_bc = BoxConstraints::tight(Size::new(w, h));
            for idx in 0..cx.child_count() {
                if let Some(child) = cx.child_at(idx) {
                    cx.layout_child(child, child_bc);
                    cx.place_child(child, Point::ZERO);
                }
            }
            bc.constrain(Size::new(w, h))
        }

        fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
            false
        }
    }
}
