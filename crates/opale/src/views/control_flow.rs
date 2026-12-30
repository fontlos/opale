//! Single-slot dynamic conditional control-flow views ([`Show`] and [`Match`]).

use std::cell::RefCell;
use std::rc::Rc;

use opale_core::layout::BoxConstraints;
use opale_core::widget::LayoutCx;
use opale_core::{NodeId, Widget};
use opale_reactive::ScopeId;
use opale_scene::{Point, Rect, Size};

use crate::mount::{AnyView, MountCx, SharedPatchQueue, SharedTextSystem, View};

type NodeSlot = Rc<RefCell<Option<NodeId>>>;
type MountedBranch = (ScopeId, NodeSlot);
type BranchBuilder = Rc<dyn Fn() -> AnyView>;

/// Transparent single-slot host widget used by [`Show`] and [`Match`].
struct SlotWidget;

impl Widget for SlotWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        // 原样透传父级约束, 使 Show/Match 内部的 Expanded 等受紧约束控件正常生效.
        let mut max_size = Size::ZERO;
        for idx in 0..cx.child_count() {
            if let Some(child) = cx.child_at(idx) {
                let size = cx.layout_child(child, bc);
                cx.place_child(child, Point::ZERO);
                max_size.width = max_size.width.max(size.width);
                max_size.height = max_size.height.max(size.height);
            }
        }
        bc.constrain(max_size)
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn forwards_flex(&self) -> bool {
        true
    }
}

/// Dispose any currently mounted branch in `active` and optionally mount a new
/// branch built by `next_view` inside a fresh child scope of `parent_scope`.
fn swap_slot_branch(
    slot_id: NodeId,
    parent_scope: ScopeId,
    patches: &SharedPatchQueue,
    text: &SharedTextSystem,
    active: &mut Option<MountedBranch>,
    next_view: Option<Box<dyn FnOnce() -> AnyView>>,
) {
    let old_node = active.take().map(|(old_scope, old_node)| {
        // 先销毁旧分支 ScopeId, 立刻取消所有子 Effect 并执行 on_cleanup.
        old_scope.dispose();
        old_node
    });

    if let Some(build_view) = next_view {
        let branch_scope = parent_scope.child();
        let mounted_node = Rc::new(RefCell::new(None));
        *active = Some((branch_scope, Rc::clone(&mounted_node)));

        let patches_for_mount = Rc::clone(patches);
        let text_for_mount = Rc::clone(text);
        patches.borrow_mut().mutate_tree(move |tree| {
            if let Some(prev) = old_node
                && let Some(prev_id) = prev.borrow_mut().take()
            {
                tree.remove_subtree(prev_id);
            }
            if !branch_scope.is_alive() {
                tree.set_children(slot_id, Vec::new());
                return;
            }
            // 在分支作用域内构造并挂载子树, 使隐式 create_signal/create_memo/create_effect 自动归属该分支.
            branch_scope.run(|| {
                let view = build_view();
                let mut sub_cx =
                    MountCx::new(tree, branch_scope, patches_for_mount, text_for_mount);
                let child_id = view.mount(&mut sub_cx);
                *mounted_node.borrow_mut() = Some(child_id);
                tree.set_children(slot_id, vec![child_id]);
            });
        });
    } else if let Some(prev) = old_node {
        patches.borrow_mut().mutate_tree(move |tree| {
            tree.set_children(slot_id, Vec::new());
            if let Some(prev_id) = prev.borrow_mut().take() {
                tree.remove_subtree(prev_id);
            }
        });
    }
}

/// Conditional view that mounts its primary branch in a child [`ScopeId`] when
/// `cond` is `true`, and either unmounts it or mounts an optional
/// [`.fallback(...)`](Show::fallback) branch when `cond` is `false`.
pub struct Show<C> {
    cond: C,
    then_branch: BranchBuilder,
    else_branch: Option<BranchBuilder>,
}

/// Create a conditional reactive [`Show`] view.
///
/// Chain [`.fallback(...)`](Show::fallback) for reactive `if / else` branching.
/// Any reactive primitives (`create_signal`, `create_memo`, `create_effect`,
/// `on_cleanup`) created inside either branch automatically bind to that
/// branch's child scope and are disposed when the condition flips.
pub fn show<C, B, V>(cond: C, builder: B) -> Show<C>
where
    C: Fn() -> bool + 'static,
    B: Fn() -> V + 'static,
    V: View,
{
    Show {
        cond,
        then_branch: Rc::new(move || builder().into_any()),
        else_branch: None,
    }
}

impl<C> Show<C> {
    /// Mount `builder` in its own child [`ScopeId`] whenever `cond` evaluates to `false`.
    pub fn fallback<B, V>(mut self, builder: B) -> Self
    where
        B: Fn() -> V + 'static,
        V: View,
    {
        self.else_branch = Some(Rc::new(move || builder().into_any()));
        self
    }
}

impl<C> View for Show<C>
where
    C: Fn() -> bool + 'static,
{
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let slot_id = cx.create_node(SlotWidget);
        let parent_scope = cx.scope();
        let patches = cx.patches();
        let text = cx.text_system();
        let then_branch = self.then_branch;
        let else_branch = self.else_branch;
        let mut last_visible: Option<bool> = None;
        let mut active: Option<MountedBranch> = None;

        parent_scope.create_effect(move || {
            let visible = (self.cond)();
            if last_visible == Some(visible) {
                return;
            }
            last_visible = Some(visible);

            let next: Option<Box<dyn FnOnce() -> AnyView>> = if visible {
                let f = Rc::clone(&then_branch);
                Some(Box::new(move || f()))
            } else {
                else_branch.as_ref().map(|fb| {
                    let f = Rc::clone(fb);
                    Box::new(move || f()) as Box<dyn FnOnce() -> AnyView>
                })
            };

            swap_slot_branch(slot_id, parent_scope, &patches, &text, &mut active, next);
        });

        slot_id
    }
}

/// Keyed multi-branch reactive view that re-mounts only when `selector` produces
/// a different `PartialEq` value, disposing the previous arm's [`ScopeId`] cleanly.
pub struct Match<S, B, K, V> {
    selector: S,
    builder: B,
    marker: std::marker::PhantomData<fn(K) -> V>,
}

/// Create a reactive [`Match`] view driven by a `PartialEq` selector.
///
/// Write native Rust `match` expressions inside `builder` while keeping
/// fine-grained deduplication: if upstream signals change without altering the
/// selected `K`, the active subtree and its child [`ScopeId`] are preserved.
pub fn match_view<S, B, K, V>(selector: S, builder: B) -> Match<S, B, K, V>
where
    S: Fn() -> K + 'static,
    B: Fn(K) -> V + 'static,
    K: PartialEq + Clone + 'static,
    V: View,
{
    Match {
        selector,
        builder,
        marker: std::marker::PhantomData,
    }
}

impl<S, B, K, V> View for Match<S, B, K, V>
where
    S: Fn() -> K + 'static,
    B: Fn(K) -> V + 'static,
    K: PartialEq + Clone + 'static,
    V: View,
{
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let slot_id = cx.create_node(SlotWidget);
        let parent_scope = cx.scope();
        let patches = cx.patches();
        let text = cx.text_system();
        let builder = Rc::new(self.builder);
        let mut last_key: Option<K> = None;
        let mut active: Option<MountedBranch> = None;

        parent_scope.create_effect(move || {
            let next_key = (self.selector)();
            if last_key.as_ref() == Some(&next_key) {
                return;
            }
            last_key = Some(next_key.clone());

            let builder_fn = Rc::clone(&builder);
            swap_slot_branch(
                slot_id,
                parent_scope,
                &patches,
                &text,
                &mut active,
                Some(Box::new(move || builder_fn(next_key).into_any())),
            );
        });

        slot_id
    }
}
