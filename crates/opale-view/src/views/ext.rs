//! Outer layout, placement, clipping, disabled, opacity, and visibility modifiers on every [`View`].

use opale_core::NodeId;
use opale_core::layout::{Alignment, EdgeInsets};
use opale_core::tree::DirtyFlags;
use opale_core::widget::{Align, Clip, Disabled, Expanded, Opacity, Padding, Visibility, Widget};
use opale_reactive::{ReadSignal, untracked};
use opale_scene::RoundedRectRadii;

use crate::mount::{MountCx, View};
use crate::prop::{IntoProp, Prop};
use crate::theme::{DisabledContext, use_disabled};

/// Extension trait providing outer layout, placement, and compositing modifiers on any [`View`].
///
/// Unlike container-owned box styles ([`Styled`](super::Styled) / [`Interactive`](super::Interactive)),
/// these modifiers control how a view sits or composites inside its parent container
/// (`margin`, `expanded`, `aligned`, `centered`, `clip`, `clip_rounded`, `disabled`,
/// `opacity`, `visible`) and never collide with container methods.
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
        ReactivePaintWrapper {
            prop: radius.into_prop(),
            build: Clip::rounded,
            apply: Clip::set_radius,
            child: self,
        }
    }

    /// Clip painting and pointer hit-testing of this view to a rounded rectangle
    /// with static or reactive independent corner `radii`.
    ///
    /// Reactive updates invalidate only `PAINT`.
    fn clip_rounded_radii(self, radii: impl IntoProp<RoundedRectRadii>) -> impl View {
        ReactivePaintWrapper {
            prop: radii.into_prop(),
            build: Clip::rounded_radii,
            apply: Clip::set_radii,
            child: self,
        }
    }

    /// Disable pointer hit-testing, keyboard focus, and input events for this view
    /// and its entire subtree while preserving layout and painting.
    ///
    /// Also propagates the effective disabled state through [`use_disabled`](crate::theme::use_disabled)
    /// so descendant themed controls switch to [`ControlState::Disabled`](opale_theme::ControlState::Disabled).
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
        ReactivePaintWrapper {
            prop: opacity.into_prop(),
            build: Opacity::new,
            apply: Opacity::set_opacity,
            child: self,
        }
    }

    /// Toggle static or reactive visibility while preserving layout space (CSS `visibility: hidden`).
    ///
    /// When `false`, layout bounds stay unchanged (preventing layout shift), while
    /// painting, pointer hit-testing, and Tab focus traversal skip this subtree.
    /// Reactive updates invalidate only `PAINT`.
    fn visible(self, visible: impl IntoProp<bool>) -> impl View {
        ReactivePaintWrapper {
            prop: visible.into_prop(),
            build: Visibility::new,
            apply: Visibility::set_visible,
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

struct ReactivePaintWrapper<W, T, V> {
    prop: Prop<T>,
    build: fn(T) -> W,
    apply: fn(&mut W, T),
    child: V,
}

impl<W, T, V> View for ReactivePaintWrapper<W, T, V>
where
    W: Widget + 'static,
    T: Copy + PartialEq + 'static,
    V: View,
{
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let initial = match &self.prop {
            Prop::Static(v) => *v,
            Prop::Reactive(getter) => untracked(getter),
        };
        let node = cx.create_node((self.build)(initial));
        let child_id = self.child.mount(cx);
        cx.tree_mut().set_children(node, vec![child_id]);

        if let Prop::Reactive(getter) = self.prop {
            let apply = self.apply;
            cx.bind_paint_with_initial(node, initial, getter, move |w: &mut W, next| {
                apply(w, next);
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
                // 静态启用无需额外 Disabled 包装节点, 沿用父级禁用上下文且零节点开销.
                self.child.mount(cx)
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
                // 合并祖先与本节点禁用态为单个 Push-Pull Memo, 消除双求值与 Effect 写信号毛刺.
                let eff: ReadSignal<bool> = match parent_disabled {
                    Some(parent) => child_scope
                        .create_memo(move || parent.get() || getter())
                        .read_only(),
                    None => child_scope.create_memo(getter).read_only(),
                };

                let initial_eff = eff.get_untracked();
                let node = cx.create_node(Disabled::new(initial_eff));
                child_scope.provide_context(DisabledContext(eff));
                let child_id = cx.mount_in_scope(child_scope, self.child);
                cx.tree_mut().set_children(node, vec![child_id]);

                let patches = cx.patches();
                let mut previous = initial_eff;
                cx.scope().create_effect(move || {
                    let next = eff.get();
                    if previous == next {
                        return;
                    }
                    previous = next;
                    let mut queue = patches.borrow_mut();
                    // 由紧随其后的 invalidate_subtree 统一标脏整棵子树并单次冒泡, 避免重复标脏.
                    queue.update_widget(node, DirtyFlags::NONE, move |w| {
                        if let Some(dis) = w.as_any_mut().and_then(|a| a.downcast_mut::<Disabled>())
                        {
                            dis.set_disabled(next);
                        }
                    });
                    // 整棵子树统一下发 PAINT | A11Y 失效, 使后代控件通过 PaintCx::is_disabled()
                    // 立即刷新禁用态绘制, 无需每个控件单独订阅 DisabledContext.
                    queue.invalidate_subtree(node, DirtyFlags::PAINT | DirtyFlags::A11Y);
                });
                node
            }
        }
    }
}
