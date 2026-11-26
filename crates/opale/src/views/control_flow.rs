//! Dynamic reactive control-flow views (`Show`, `MatchView`, and keyed `ForEach`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;

use opale_core::{AlignItems, Flex, Justify, NodeId, Point, Rect, Widget};
use opale_reactive::ScopeId;

use super::container::{BoxStyle, impl_box_style_methods};
use crate::mount::{AnyView, MountCx, SharedPatchQueue, View};

type NodeSlot = Rc<RefCell<Option<NodeId>>>;
type MountedBranch = (ScopeId, NodeSlot);
type BranchBuilder = Rc<dyn Fn() -> AnyView>;

/// Transparent single-slot host widget used by [`Show`] and [`MatchView`].
struct SlotWidget;

impl Widget for SlotWidget {
    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }
}

/// Dispose any currently mounted branch in `active` and optionally mount a new
/// branch built by `next_view` inside a fresh child scope of `parent_scope`.
fn swap_slot_branch(
    slot_id: NodeId,
    parent_scope: ScopeId,
    patches: &SharedPatchQueue,
    active: &Rc<RefCell<Option<MountedBranch>>>,
    next_view: Option<Box<dyn FnOnce() -> AnyView>>,
) {
    let old_node = active.borrow_mut().take().map(|(old_scope, old_node)| {
        // 先销毁旧分支 ScopeId, 立刻取消所有子 Effect 并执行 on_cleanup.
        old_scope.dispose();
        old_node
    });

    if let Some(build_view) = next_view {
        let branch_scope = parent_scope.child();
        let mounted_node = Rc::new(RefCell::new(None));
        *active.borrow_mut() = Some((branch_scope, Rc::clone(&mounted_node)));

        let patches_for_mount = Rc::clone(patches);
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
                let mut sub_cx = MountCx::new(tree, branch_scope, patches_for_mount);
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
        let then_branch = self.then_branch;
        let else_branch = self.else_branch;
        let last_visible: Rc<RefCell<Option<bool>>> = Rc::new(RefCell::new(None));
        let active: Rc<RefCell<Option<MountedBranch>>> = Rc::new(RefCell::new(None));

        parent_scope.create_effect(move || {
            let visible = (self.cond)();
            if *last_visible.borrow() == Some(visible) {
                return;
            }
            *last_visible.borrow_mut() = Some(visible);

            let next: Option<Box<dyn FnOnce() -> AnyView>> = if visible {
                let f = Rc::clone(&then_branch);
                Some(Box::new(move || f()))
            } else {
                else_branch.as_ref().map(|fb| {
                    let f = Rc::clone(fb);
                    Box::new(move || f()) as Box<dyn FnOnce() -> AnyView>
                })
            };

            swap_slot_branch(slot_id, parent_scope, &patches, &active, next);
        });

        slot_id
    }
}

/// Keyed multi-branch reactive view that re-mounts only when `selector` produces
/// a different `PartialEq` value, disposing the previous arm's [`ScopeId`] cleanly.
pub struct MatchView<S, B, K, V> {
    selector: S,
    builder: B,
    _marker: std::marker::PhantomData<fn(K) -> V>,
}

/// Create a reactive [`MatchView`] driven by a `PartialEq` selector.
///
/// Write native Rust `match` expressions inside `builder` while keeping
/// fine-grained deduplication: if upstream signals change without altering the
/// selected `K`, the active subtree and its child [`ScopeId`] are preserved.
pub fn match_view<S, B, K, V>(selector: S, builder: B) -> MatchView<S, B, K, V>
where
    S: Fn() -> K + 'static,
    B: Fn(K) -> V + 'static,
    K: PartialEq + Clone + 'static,
    V: View,
{
    MatchView {
        selector,
        builder,
        _marker: std::marker::PhantomData,
    }
}

impl<S, B, K, V> View for MatchView<S, B, K, V>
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
        let builder = Rc::new(self.builder);
        let last_key: Rc<RefCell<Option<K>>> = Rc::new(RefCell::new(None));
        let active: Rc<RefCell<Option<MountedBranch>>> = Rc::new(RefCell::new(None));

        parent_scope.create_effect(move || {
            let next_key = (self.selector)();
            if last_key.borrow().as_ref() == Some(&next_key) {
                return;
            }
            *last_key.borrow_mut() = Some(next_key.clone());

            let builder_fn = Rc::clone(&builder);
            swap_slot_branch(
                slot_id,
                parent_scope,
                &patches,
                &active,
                Some(Box::new(move || builder_fn(next_key).into_any())),
            );
        });

        slot_id
    }
}

/// Keyed dynamic list view that reconciles items, reusing surviving `(NodeId, ScopeId)` pairs
/// and disposing removed items cleanly, with optional box styling.
pub struct ForEach<I, KFn, B, T, K, V> {
    horizontal: bool,
    gap: f64,
    justify: Justify,
    align: AlignItems,
    style: BoxStyle,
    items: I,
    key_fn: KFn,
    builder: B,
    _marker: std::marker::PhantomData<fn(T) -> (K, V)>,
}

/// Create a keyed reactive [`ForEach`] view (defaults to vertical `Column`, customizable via
/// `.horizontal()`, `.gap()`, `.justify()`, `.align()`, and shared box-style methods).
///
/// Any reactive primitives created inside `builder` automatically bind to the
/// item's own child scope and are disposed when that key is removed.
pub fn for_each<I, KFn, B, T, K, V>(
    items: I,
    key_fn: KFn,
    builder: B,
) -> ForEach<I, KFn, B, T, K, V>
where
    I: Fn() -> Vec<T> + 'static,
    KFn: Fn(&T) -> K + 'static,
    B: Fn(T) -> V + 'static,
    T: 'static,
    K: Eq + Hash + Clone + 'static,
    V: View,
{
    ForEach {
        horizontal: false,
        gap: 0.0,
        justify: Justify::Start,
        align: AlignItems::Start,
        style: BoxStyle::default(),
        items,
        key_fn,
        builder,
        _marker: std::marker::PhantomData,
    }
}

impl<I, KFn, B, T, K, V> ForEach<I, KFn, B, T, K, V> {
    /// Lay out reconciled items horizontally (`Row`).
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }

    /// Set spacing between consecutive items.
    pub fn gap(mut self, gap: f64) -> Self {
        self.gap = gap;
        self
    }

    /// Set main-axis distribution (`justify-content`).
    pub fn justify(mut self, justify: Justify) -> Self {
        self.justify = justify;
        self
    }

    /// Pack items at the start of the main axis.
    pub fn justify_start(self) -> Self {
        self.justify(Justify::Start)
    }

    /// Center items along the main axis.
    pub fn justify_center(self) -> Self {
        self.justify(Justify::Center)
    }

    /// Pack items at the end of the main axis.
    pub fn justify_end(self) -> Self {
        self.justify(Justify::End)
    }

    /// Distribute free space evenly between items along the main axis.
    pub fn justify_between(self) -> Self {
        self.justify(Justify::SpaceBetween)
    }

    /// Distribute free space evenly before, between, and after items along the main axis.
    pub fn justify_evenly(self) -> Self {
        self.justify(Justify::SpaceEvenly)
    }

    /// Set cross-axis alignment (`align-items`).
    pub fn align(mut self, align: AlignItems) -> Self {
        self.align = align;
        self
    }

    /// Align items to the start of the cross axis.
    pub fn align_start(self) -> Self {
        self.align(AlignItems::Start)
    }

    /// Center items along the cross axis.
    pub fn align_center(self) -> Self {
        self.align(AlignItems::Center)
    }

    /// Align items to the end of the cross axis.
    pub fn align_end(self) -> Self {
        self.align(AlignItems::End)
    }

    /// Stretch items to fill the cross-axis extent.
    pub fn stretch(self) -> Self {
        self.align(AlignItems::Stretch)
    }

    impl_box_style_methods!();
}

impl<I, KFn, B, T, K, V> View for ForEach<I, KFn, B, T, K, V>
where
    I: Fn() -> Vec<T> + 'static,
    KFn: Fn(&T) -> K + 'static,
    B: Fn(T) -> V + 'static,
    T: 'static,
    K: Eq + Hash + Clone + 'static,
    V: View,
{
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let base = if self.horizontal {
            Flex::row()
        } else {
            Flex::column()
        };
        let flex = base.gap(self.gap).justify(self.justify).align(self.align);
        let host_id = cx.create_node(flex);
        let parent_scope = cx.scope();
        let patches = cx.patches();
        let builder = Rc::new(self.builder);
        let entries: Rc<RefCell<HashMap<K, MountedBranch>>> = Rc::new(RefCell::new(HashMap::new()));

        parent_scope.create_effect(move || {
            let next_items = (self.items)();
            let mut seen = HashSet::with_capacity(next_items.len());
            let mut ordered_cells: Vec<NodeSlot> = Vec::with_capacity(next_items.len());
            let mut to_mount: Vec<(ScopeId, T, NodeSlot)> = Vec::new();

            {
                let mut map = entries.borrow_mut();
                for item in next_items {
                    let key = (self.key_fn)(&item);
                    if !seen.insert(key.clone()) {
                        continue;
                    }
                    if let Some((_, existing_cell)) = map.get(&key) {
                        // 已存在的 key 复用其节点与 ScopeId, 不重建子树.
                        ordered_cells.push(Rc::clone(existing_cell));
                    } else {
                        let item_scope = parent_scope.child();
                        let cell = Rc::new(RefCell::new(None));
                        map.insert(key, (item_scope, Rc::clone(&cell)));
                        ordered_cells.push(Rc::clone(&cell));
                        to_mount.push((item_scope, item, cell));
                    }
                }

                // 收集已移除的 key, 先销毁其 ScopeId 再排入子树移除.
                let removed_keys: Vec<K> =
                    map.keys().filter(|k| !seen.contains(*k)).cloned().collect();
                let mut to_remove = Vec::with_capacity(removed_keys.len());
                for key in removed_keys {
                    if let Some((old_scope, old_cell)) = map.remove(&key) {
                        old_scope.dispose();
                        to_remove.push(old_cell);
                    }
                }

                let builder_fn = Rc::clone(&builder);
                let patches_for_mount = Rc::clone(&patches);
                patches.borrow_mut().mutate_tree(move |tree| {
                    for cell in to_remove {
                        if let Some(node_id) = cell.borrow_mut().take() {
                            tree.remove_subtree(node_id);
                        }
                    }

                    for (item_scope, item, cell) in to_mount {
                        if !item_scope.is_alive() {
                            continue;
                        }
                        item_scope.run(|| {
                            let view = builder_fn(item);
                            let mut sub_cx =
                                MountCx::new(tree, item_scope, Rc::clone(&patches_for_mount));
                            let node_id = view.mount(&mut sub_cx);
                            *cell.borrow_mut() = Some(node_id);
                        });
                    }

                    let ordered_ids: Vec<NodeId> = ordered_cells
                        .iter()
                        .filter_map(|cell| *cell.borrow())
                        .collect();
                    tree.set_children(host_id, ordered_ids);
                });
            }
        });

        self.style.wrap_if_styled(cx, host_id)
    }
}
