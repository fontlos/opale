//! Outer layout and placement modifiers available on every [`View`].

use opale_core::{Align, Alignment, Clip, EdgeInsets, Expanded, NodeId, Padding, Widget};

use crate::mount::{MountCx, View};

/// Extension trait providing outer layout and placement modifiers on any [`View`].
///
/// Unlike container-owned box styles (`padding`, `background`, `border`, `align`),
/// these modifiers control how a view sits inside its parent container (`margin`,
/// `expanded`, `aligned`, `centered`, `clip`) and never collide with container methods.
pub trait ViewExt: View + Sized {
    /// Add outer spacing around this view (outside any background or border).
    fn margin(self, insets: impl Into<EdgeInsets>) -> impl View {
        WrapperView {
            widget: Padding::new(insets),
            child: self,
        }
    }

    /// Claim proportional remaining main-axis space inside a parent [`row`](super::row)
    /// or [`column`](super::column).
    ///
    /// Apply `.expanded(...)` as the outermost modifier so the parent flex
    /// container directly observes its flex weight.
    fn expanded(self, flex: f64) -> impl View {
        WrapperView {
            widget: Expanded::new(flex),
            child: self,
        }
    }

    /// Position this view inside its parent's available space using [`Alignment`].
    fn aligned(self, alignment: Alignment) -> impl View {
        WrapperView {
            widget: Align::new(alignment),
            child: self,
        }
    }

    /// Center this view inside its parent's available space.
    fn centered(self) -> impl View {
        self.aligned(Alignment::CENTER)
    }

    /// Clip painting and pointer hit-testing of this view to its laid-out bounds.
    fn clip(self) -> impl View {
        WrapperView {
            widget: Clip::new(),
            child: self,
        }
    }
}

impl<V: View + Sized> ViewExt for V {}

struct WrapperView<W, V> {
    widget: W,
    child: V,
}

impl<W: Widget + 'static, V: View> View for WrapperView<W, V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let node = cx.create_node(self.widget);
        let child_id = self.child.mount(cx);
        cx.tree_mut().set_children(node, vec![child_id]);
        node
    }
}
