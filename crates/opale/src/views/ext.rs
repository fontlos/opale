//! Outer layout, placement, clipping, disabled, opacity, and visibility modifiers on every [`View`].

use opale_core::NodeId;
use opale_core::layout::{Alignment, EdgeInsets};
use opale_core::widget::{Align, Clip, Disabled, Expanded, Opacity, Padding, Visibility, Widget};
use opale_reactive::{ReadSignal, untracked};

use crate::mount::{MountCx, View};
use crate::prop::{IntoProp, Prop};
use crate::theme::{DisabledContext, use_disabled};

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

    /// Clip painting and pointer hit-testing of this view to a rounded rectangle
    /// with static or reactive corner `radius`.
    ///
    /// Reactive updates invalidate only `PAINT`.
    fn clip_rounded(self, radius: impl IntoProp<f64>) -> impl View {
        ClipRoundedView {
            radius: radius.into_prop(),
            child: self,
        }
    }

    /// Disable pointer hit-testing, keyboard focus, and input events for this view
    /// and its entire subtree while preserving layout and painting.
    ///
    /// Also propagates the effective disabled state through [`use_disabled`](crate::style::use_disabled)
    /// so descendant themed controls switch to [`ControlState::Disabled`](crate::style::ControlState::Disabled).
    /// Reactive updates invalidate only `PAINT | A11Y`.
    fn disabled(self, disabled: impl IntoProp<bool>) -> impl View {
        DisabledView {
            disabled: disabled.into_prop(),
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

struct ClipRoundedView<V> {
    radius: Prop<f64>,
    child: V,
}

impl<V: View> View for ClipRoundedView<V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let initial = match &self.radius {
            Prop::Static(r) => *r,
            Prop::Reactive(getter) => untracked(getter),
        };
        let node = cx.create_node(Clip::rounded(initial));
        let child_id = self.child.mount(cx);
        cx.tree_mut().set_children(node, vec![child_id]);

        if let Prop::Reactive(getter) = self.radius {
            cx.bind_paint(node, getter, |w: &mut Clip, next| {
                w.set_radius(next);
            });
        }
        node
    }
}

struct DisabledView<V> {
    disabled: Prop<bool>,
    child: V,
}

impl<V: View> View for DisabledView<V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let parent_disabled = use_disabled();

        match self.disabled {
            Prop::Static(false) => {
                // 静态启用且无新上下文覆盖时, 沿用父级禁用上下文, 零额外 Effect 开销.
                let node = cx.create_node(Disabled::new(false));
                let child_id = self.child.mount(cx);
                cx.tree_mut().set_children(node, vec![child_id]);
                node
            }
            Prop::Static(true) => {
                let child_scope = cx.scope().child();
                let eff = child_scope.create_signal(true).read_only();
                child_scope.provide_context(DisabledContext(eff));
                let node = cx.create_node(Disabled::new(true));
                let child_id = cx.mount_in_scope(child_scope, self.child);
                cx.tree_mut().set_children(node, vec![child_id]);
                node
            }
            Prop::Reactive(getter) => {
                let child_scope = cx.scope().child();
                let initial_local = untracked(&getter);
                let mut local_sig = child_scope.create_signal(initial_local);
                // 合并祖先与本节点禁用态, 下游控件只需读取 use_disabled() 即可获知有效状态.
                let eff: ReadSignal<bool> = match parent_disabled {
                    Some(parent) => child_scope
                        .create_memo(move || parent.get() || local_sig.get())
                        .read_only(),
                    None => local_sig.read_only(),
                };
                child_scope.create_effect(move || {
                    local_sig.set_if_changed(getter());
                });

                let initial_eff = eff.get_untracked();
                let node = cx.create_node(Disabled::new(initial_eff));
                child_scope.provide_context(DisabledContext(eff));
                let child_id = cx.mount_in_scope(child_scope, self.child);
                cx.tree_mut().set_children(node, vec![child_id]);

                cx.bind_paint_and_a11y(
                    node,
                    move || eff.get(),
                    |w: &mut Disabled, next| {
                        w.set_disabled(next);
                    },
                );
                node
            }
        }
    }
}
