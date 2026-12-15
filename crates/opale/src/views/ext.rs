//! Outer layout, placement, opacity, and visibility modifiers available on every [`View`].

use opale_core::NodeId;
use opale_core::layout::{Alignment, EdgeInsets};
use opale_core::widget::{Align, Clip, Expanded, Opacity, Padding, Visibility, Widget};

use crate::mount::{MountCx, View};
use crate::prop::{IntoProp, Prop};

/// Extension trait providing outer layout, placement, and compositing modifiers on any [`View`].
///
/// Unlike container-owned box styles (`padding`, `background`, `border`, `align`),
/// these modifiers control how a view sits or composites inside its parent container
/// (`margin`, `expanded`, `aligned`, `centered`, `clip`, `opacity`, `visible`) and
/// never collide with container methods.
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

    /// Apply static or reactive group opacity (`0.0..=1.0`) to this subtree.
    ///
    /// Reactive updates invalidate only `PAINT` and reuse clean child fragments.
    fn opacity(self, opacity: impl IntoProp<f32>) -> impl View {
        OpacityView {
            opacity: opacity.into_prop(),
            child: self,
        }
    }

    /// Toggle static or reactive visibility while preserving layout space (CSS `visibility: hidden`).
    ///
    /// When `false`, layout bounds stay unchanged (preventing layout shift), while
    /// painting, pointer hit-testing, and Tab focus traversal skip this subtree.
    /// Reactive updates invalidate only `PAINT`.
    fn visible(self, visible: impl IntoProp<bool>) -> impl View {
        VisibilityView {
            visible: visible.into_prop(),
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

struct OpacityView<V> {
    opacity: Prop<f32>,
    child: V,
}

impl<V: View> View for OpacityView<V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let initial = match &self.opacity {
            Prop::Static(v) => *v,
            Prop::Reactive(_) => 1.0,
        };
        let node = cx.create_node(Opacity::new(initial));
        let child_id = self.child.mount(cx);
        cx.tree_mut().set_children(node, vec![child_id]);

        if let Prop::Reactive(getter) = self.opacity {
            cx.bind_paint(node, getter, |w: &mut Opacity, next| {
                w.set_opacity(next);
            });
        }
        node
    }
}

struct VisibilityView<V> {
    visible: Prop<bool>,
    child: V,
}

impl<V: View> View for VisibilityView<V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let initial = match &self.visible {
            Prop::Static(v) => *v,
            Prop::Reactive(_) => true,
        };
        let node = cx.create_node(Visibility::new(initial));
        let child_id = self.child.mount(cx);
        cx.tree_mut().set_children(node, vec![child_id]);

        if let Prop::Reactive(getter) = self.visible {
            cx.bind_paint(node, getter, |w: &mut Visibility, next| {
                w.set_visible(next);
            });
        }
        node
    }
}
