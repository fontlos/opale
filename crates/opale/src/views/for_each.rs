//! Keyed dynamic reactive list view ([`ForEach`]).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;

use opale_core::NodeId;
use opale_core::layout::{AlignItems, Justify};
use opale_core::widget::Flex;
use opale_reactive::ScopeId;

use super::box_style::{BoxStyle, impl_box_style_methods};
use crate::mount::{MountCx, View};

type NodeSlot = Rc<RefCell<Option<NodeId>>>;
type MountedItem = (ScopeId, NodeSlot);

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
        let text = cx.text_system();
        let builder = Rc::new(self.builder);
        let entries: Rc<RefCell<HashMap<K, MountedItem>>> = Rc::new(RefCell::new(HashMap::new()));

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
                let text_for_mount = Rc::clone(&text);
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
                            let mut sub_cx = MountCx::new(
                                tree,
                                item_scope,
                                Rc::clone(&patches_for_mount),
                                Rc::clone(&text_for_mount),
                            );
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
