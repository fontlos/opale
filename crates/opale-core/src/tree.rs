//! Flat generational-arena retained UI tree with incremental layout and 3-phase event routing.

mod event;
mod layout;
mod paint;

use std::collections::HashMap;
use std::sync::Arc;

use kurbo::{Point, Rect, Size, Vec2};
use opale_platform::command::CursorIcon;
use opale_platform::event::PointerId;
use opale_scene::SceneFragment;

pub use crate::arena::NodeId;
pub use crate::dirty::DirtyFlags;

use crate::Widget;
use crate::a11y::Semantics;
use crate::arena::Arena;
use crate::layout::BoxConstraints;
use crate::patch::{PatchQueue, TreePatch};

struct Node {
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    // 采用安全的 take-and-restore 机制在 layout/paint/event 期间把 &mut UiTree 交给上下文,
    // 无需 RefCell 也无需 unsafe.
    widget: Option<Box<dyn Widget>>,
    dirty: DirtyFlags,
    last_constraints: Option<BoxConstraints>,
    size: Size,
    origin: Point,
    world_origin: Point,
    last_child_offset: Vec2,
    needs_world_sync: bool,
    // 本节点及可见子树在节点局部坐标下的保守视觉包围盒 (含外阴影/焦点环溢出), 用于安全视口剔除与脏区计算.
    visual_bounds: Option<Rect>,
    visual_bounds_dirty: bool,
    // 上一已绘制帧中该节点在世界坐标下被裁切后的视觉包围盒, 用于计算移位/缩容/移除时的旧区域脏矩形.
    last_painted_world_rect: Option<Rect>,
    last_painted_world_origin: Option<Point>,
    semantics: Semantics,
    cached_fragment: Option<Arc<SceneFragment>>,
    // 缓存片段是否在视口剔除下生成 (true 表示跳过了部分不可见后代, 仅当 cull_rect 一致时可复用).
    cached_fragment_culled: bool,
    cached_cull_rect: Option<Rect>,
}

impl Node {
    fn new(parent: Option<NodeId>, widget: Box<dyn Widget>) -> Self {
        Self {
            parent,
            children: Vec::new(),
            widget: Some(widget),
            dirty: DirtyFlags::INITIAL,
            last_constraints: None,
            size: Size::ZERO,
            origin: Point::ZERO,
            world_origin: Point::ZERO,
            last_child_offset: Vec2::ZERO,
            needs_world_sync: true,
            visual_bounds: None,
            visual_bounds_dirty: true,
            last_painted_world_rect: None,
            last_painted_world_origin: None,
            semantics: Semantics::default(),
            cached_fragment: None,
            cached_fragment_culled: false,
            cached_cull_rect: None,
        }
    }

    fn world_rect(&self) -> Rect {
        Rect::from_origin_size(self.world_origin, self.size)
    }
}

#[derive(Default)]
pub(super) struct TreeScratch {
    pub(super) world_sync: Vec<(NodeId, Point, bool)>,
    pub(super) node_stack: Vec<NodeId>,
    pub(super) dispatch_path: Vec<NodeId>,
    pub(super) hover_path: Vec<NodeId>,
    pub(super) focusables: Vec<NodeId>,
}

impl TreeScratch {
    fn trim(&mut self) {
        fn trim_buf<T>(buf: &mut Vec<T>) {
            buf.clear();
            if buf.capacity() > 64 {
                buf.shrink_to_fit();
            }
        }
        trim_buf(&mut self.world_sync);
        trim_buf(&mut self.node_stack);
        trim_buf(&mut self.dispatch_path);
        trim_buf(&mut self.hover_path);
        trim_buf(&mut self.focusables);
    }
}

/// The retained node tree backed by a generational arena.
///
/// Owns layout caching, Z-order hit-testing, keyboard focus, pointer capture,
/// hover synthesis, and Capture -> Target -> Bubble event dispatch.
pub struct UiTree {
    nodes: Arena<Node>,
    root: NodeId,
    focused: Option<NodeId>,
    pointer_captures: HashMap<PointerId, NodeId>,
    hovered_path: Vec<NodeId>,
    active_cursor: CursorIcon,
    // 所有空节点/不可见节点/被剔除节点共享同一份零开销空片段, 避免重复 Arc 堆分配.
    empty_fragment: Arc<SceneFragment>,
    // 记录卸载或解绑子节点留下的旧视觉区域, 在下一次 paint_with_damage 时一并合入脏区.
    pending_damage: Vec<Rect>,
    has_painted_once: bool,
    // 复用遍历与事件路由临时缓冲, 消除稳态帧每趟堆分配.
    scratch: TreeScratch,
}

impl UiTree {
    /// Create a tree containing `root` as its root widget.
    pub fn new(root: impl Widget + 'static) -> Self {
        Self::from_boxed(Box::new(root))
    }

    /// Create a tree from a type-erased root widget.
    pub fn from_boxed(root: Box<dyn Widget>) -> Self {
        let mut nodes = Arena::new();
        let root_id = nodes.insert(Node::new(None, root));
        Self {
            nodes,
            root: root_id,
            focused: None,
            pointer_captures: HashMap::new(),
            hovered_path: Vec::new(),
            active_cursor: CursorIcon::Default,
            empty_fragment: Arc::new(SceneFragment::default()),
            pending_damage: Vec::new(),
            has_painted_once: false,
            scratch: TreeScratch::default(),
        }
    }

    /// The root node identifier.
    pub const fn root_id(&self) -> NodeId {
        self.root
    }

    /// Whether `id` currently points to a live node in this tree.
    pub fn contains(&self, id: NodeId) -> bool {
        self.nodes.contains(id)
    }

    /// Total number of live nodes in the tree.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the tree has no nodes (always `false` because a root always exists).
    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 0
    }

    /// Return the parent of `id`, if it exists and is not the root.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.get(id)?.parent
    }

    /// Return the direct children of `id` in visual order.
    pub fn children(&self, id: NodeId) -> Option<&[NodeId]> {
        Some(&self.nodes.get(id)?.children)
    }

    /// The currently focused interactive (visible and enabled) node, if any.
    pub fn focused(&self) -> Option<NodeId> {
        self.focused.filter(|&id| self.is_node_interactive(id))
    }

    /// Whether `id` or any ancestor up to the root is currently disabled.
    pub fn is_node_disabled(&self, id: NodeId) -> bool {
        let mut cursor = Some(id);
        while let Some(cur) = cursor {
            let Some(node) = self.nodes.get(cur) else {
                return false;
            };
            if node.widget.as_deref().is_some_and(Widget::is_disabled) {
                return true;
            }
            cursor = node.parent;
        }
        false
    }

    /// Whether `id` and all ancestors up to the root are live, visible, and enabled.
    pub(crate) fn is_node_interactive(&self, id: NodeId) -> bool {
        let mut cursor = Some(id);
        while let Some(cur) = cursor {
            let Some(node) = self.nodes.get(cur) else {
                return false;
            };
            if node
                .widget
                .as_deref()
                .is_some_and(|w| !w.is_visible() || w.is_disabled())
            {
                return false;
            }
            cursor = node.parent;
        }
        true
    }

    /// The node currently capturing events for `pointer`, if any.
    pub fn pointer_capture(&self, pointer: PointerId) -> Option<NodeId> {
        self.pointer_captures.get(&pointer).copied()
    }

    /// The root-to-leaf path currently hovered by the primary pointer.
    pub fn hovered_path(&self) -> &[NodeId] {
        &self.hovered_path
    }

    /// The last mouse cursor icon synchronized to the host for this tree.
    pub const fn active_cursor(&self) -> CursorIcon {
        self.active_cursor
    }

    /// Append a child widget to `parent`, marking `parent` dirty for layout and paint.
    ///
    /// Returns `None` if `parent` is not a live node.
    pub fn add_child(&mut self, parent: NodeId, widget: impl Widget + 'static) -> Option<NodeId> {
        self.add_boxed_child(parent, Box::new(widget))
    }

    /// Append a type-erased child widget to `parent`.
    pub fn add_boxed_child(&mut self, parent: NodeId, widget: Box<dyn Widget>) -> Option<NodeId> {
        if !self.nodes.contains(parent) {
            return None;
        }
        let child_id = self.nodes.insert(Node::new(Some(parent), widget));
        if let Some(parent_node) = self.nodes.get_mut(parent) {
            parent_node.children.push(child_id);
        }
        self.mark_dirty(
            parent,
            DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_PAINT | DirtyFlags::A11Y,
        );
        Some(child_id)
    }

    /// Allocate a detached node not yet attached to any parent (useful for dynamic lists).
    pub fn create_detached(&mut self, widget: Box<dyn Widget>) -> NodeId {
        self.nodes.insert(Node::new(None, widget))
    }

    /// Replace `parent`'s ordered children with `children`, updating parent links and dirty flags.
    ///
    /// Duplicate IDs, self-references, the root node, and ancestors of `parent` (which would form
    /// cycles) are silently filtered out. Existing nodes omitted from `children` are detached
    /// (call [`remove_subtree`](Self::remove_subtree) to free dropped branches). Returns `false` if
    /// `parent` is not live.
    pub fn set_children(&mut self, parent: NodeId, children: Vec<NodeId>) -> bool {
        if !self.nodes.contains(parent) {
            return false;
        }
        let mut valid_children = Vec::with_capacity(children.len());
        for id in children {
            if id == parent
                || id == self.root
                || !self.nodes.contains(id)
                || valid_children.contains(&id)
                || self.is_ancestor(id, parent)
            {
                continue;
            }
            valid_children.push(id);
        }

        // 先解除旧子节点的 parent 指向, 再写入新子节点列表并建立新 parent 指向.
        let old_children = self
            .nodes
            .get_mut(parent)
            .map(|node| std::mem::take(&mut node.children))
            .unwrap_or_default();
        for old_child in old_children {
            if let Some(child_node) = self.nodes.get_mut(old_child)
                && child_node.parent == Some(parent)
            {
                child_node.parent = None;
                if !valid_children.contains(&old_child)
                    && let Some(prev_rect) = child_node.last_painted_world_rect.take()
                {
                    self.pending_damage.push(prev_rect);
                }
            }
        }

        let mut stolen_parents = Vec::new();
        for &child in &valid_children {
            if let Some(prev_parent) = self.nodes.get(child).and_then(|n| n.parent)
                && prev_parent != parent
                && let Some(prev_node) = self.nodes.get_mut(prev_parent)
            {
                prev_node.children.retain(|&c| c != child);
                if !stolen_parents.contains(&prev_parent) {
                    stolen_parents.push(prev_parent);
                }
            }
            if let Some(child_node) = self.nodes.get_mut(child) {
                child_node.parent = Some(parent);
                child_node.needs_world_sync = true;
            }
        }

        for prev_parent in stolen_parents {
            self.mark_dirty(
                prev_parent,
                DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_PAINT | DirtyFlags::A11Y,
            );
        }

        if let Some(parent_node) = self.nodes.get_mut(parent) {
            parent_node.children = valid_children;
            parent_node.needs_world_sync = true;
        }
        self.mark_dirty(
            parent,
            DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_PAINT | DirtyFlags::A11Y,
        );
        true
    }

    /// Inspect accessibility [`Semantics`] attached to `id`.
    pub fn semantics(&self, id: NodeId) -> Option<&Semantics> {
        Some(&self.nodes.get(id)?.semantics)
    }

    /// Inspect effective accessibility [`Semantics`] for `id`, merging inherited
    /// ancestor [`Disabled`](crate::widget::Disabled) state into `semantics.disabled`.
    pub fn effective_semantics(&self, id: NodeId) -> Option<Semantics> {
        let mut sem = self.nodes.get(id)?.semantics.clone();
        if self.is_node_disabled(id) {
            sem.disabled = true;
            sem.focusable = false;
        }
        Some(sem)
    }

    /// Replace accessibility [`Semantics`] on `id` and mark `DirtyFlags::A11Y`.
    pub fn set_semantics(&mut self, id: NodeId, semantics: Semantics) -> bool {
        let Some(node) = self.nodes.get_mut(id) else {
            return false;
        };
        node.semantics = semantics;
        self.mark_dirty(id, DirtyFlags::A11Y);
        true
    }

    /// Apply all queued [`TreePatch`] mutations in FIFO order and return the union of dirty flags touched.
    pub fn apply_patches(&mut self, queue: &mut PatchQueue) -> DirtyFlags {
        let mut touched = DirtyFlags::NONE;
        for patch in queue.take_all() {
            match patch {
                TreePatch::UpdateWidget { node, dirty, apply } => {
                    let Some(mut widget) = self.nodes.get_mut(node).and_then(|n| n.widget.take())
                    else {
                        continue;
                    };
                    apply(widget.as_mut());
                    if let Some(slot) = self.nodes.get_mut(node) {
                        slot.widget = Some(widget);
                    }
                    self.mark_dirty(node, dirty);
                    touched |= dirty;
                }
                TreePatch::SetSemantics { node, semantics } => {
                    if self.set_semantics(node, semantics) {
                        touched |= DirtyFlags::A11Y;
                    }
                }
                TreePatch::InvalidateSubtree { node, dirty } => {
                    if self.invalidate_subtree(node, dirty) {
                        touched |= dirty;
                    }
                }
                TreePatch::MutateTree(mutator) => {
                    mutator(self);
                    touched |= DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::A11Y;
                }
            }
        }
        if !touched.is_empty() {
            self.prune_stale_captures();
            self.sync_world_origins_if_needed();
        }
        touched
    }

    /// Remove `id` and its entire subtree, clearing any dangling focus/capture/hover references.
    ///
    /// Returns `false` if `id` does not exist or is the root.
    pub fn remove_subtree(&mut self, id: NodeId) -> bool {
        if id == self.root || !self.nodes.contains(id) {
            return false;
        }

        let parent = self.nodes.get(id).and_then(|node| node.parent);
        if let Some(parent_id) = parent
            && let Some(parent_node) = self.nodes.get_mut(parent_id)
        {
            parent_node.children.retain(|&child| child != id);
        }

        self.scratch.node_stack.clear();
        self.scratch.node_stack.push(id);
        while let Some(current) = self.scratch.node_stack.pop() {
            if let Some(node) = self.nodes.remove(current) {
                if let Some(prev_rect) = node.last_painted_world_rect {
                    self.pending_damage.push(prev_rect);
                }
                if self.focused == Some(current) {
                    self.focused = None;
                }
                self.pointer_captures
                    .retain(|_, &mut target| target != current);
                self.hovered_path.retain(|&hovered| hovered != current);
                self.scratch.node_stack.extend(node.children);
            }
        }

        if let Some(parent_id) = parent {
            self.mark_dirty(
                parent_id,
                DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_PAINT | DirtyFlags::A11Y,
            );
        }
        true
    }

    /// Mark `id` with `flags` and bubble `SUBTREE_*` bits up to the root.
    pub fn mark_dirty(&mut self, id: NodeId, flags: DirtyFlags) {
        if flags.is_empty() {
            return;
        }
        let marks_visual = flags.intersects(
            DirtyFlags::LAYOUT
                | DirtyFlags::PAINT
                | DirtyFlags::TRANSFORM
                | DirtyFlags::SUBTREE_LAYOUT
                | DirtyFlags::SUBTREE_PAINT
                | DirtyFlags::SUBTREE_TRANSFORM,
        );
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        node.dirty.insert(flags);
        if marks_visual {
            node.visual_bounds_dirty = true;
        }
        if flags.intersects(DirtyFlags::TRANSFORM) {
            node.needs_world_sync = true;
        }

        let bubble = flags.subtree_bubble();
        if bubble.is_empty() {
            return;
        }

        let mut cursor = node.parent;
        while let Some(ancestor_id) = cursor {
            let Some(ancestor) = self.nodes.get_mut(ancestor_id) else {
                break;
            };
            // 若祖先已具备全部待冒泡脏位且视觉边界已标脏, 提前剪枝停止向上遍历.
            if ancestor.dirty.contains(bubble) && (!marks_visual || ancestor.visual_bounds_dirty) {
                break;
            }
            ancestor.dirty.insert(bubble);
            if marks_visual {
                ancestor.visual_bounds_dirty = true;
            }
            cursor = ancestor.parent;
        }
    }

    /// Mark `id` and every descendant in its subtree dirty with `flags`, and bubble
    /// ancestor `SUBTREE_*` bits up to the root.
    ///
    /// Returns `false` if `id` is not a live node or `flags` is empty.
    pub fn invalidate_subtree(&mut self, id: NodeId, flags: DirtyFlags) -> bool {
        if flags.is_empty() || !self.nodes.contains(id) {
            return false;
        }
        let marks_visual = flags.intersects(
            DirtyFlags::LAYOUT
                | DirtyFlags::PAINT
                | DirtyFlags::TRANSFORM
                | DirtyFlags::SUBTREE_LAYOUT
                | DirtyFlags::SUBTREE_PAINT
                | DirtyFlags::SUBTREE_TRANSFORM,
        );
        let bubble = flags.subtree_bubble();
        self.scratch.node_stack.clear();
        self.scratch.node_stack.push(id);
        while let Some(cur) = self.scratch.node_stack.pop() {
            let Some(node) = self.nodes.get_mut(cur) else {
                continue;
            };
            node.dirty.insert(flags);
            if marks_visual {
                node.visual_bounds_dirty = true;
            }
            if !node.children.is_empty() {
                node.dirty.insert(bubble);
                self.scratch
                    .node_stack
                    .extend(node.children.iter().copied());
            }
        }
        // 将子树根以上的祖先链路同步标上 SUBTREE_* 脏位.
        let mut cursor = self.nodes.get(id).and_then(|n| n.parent);
        while let Some(ancestor_id) = cursor {
            let Some(ancestor) = self.nodes.get_mut(ancestor_id) else {
                break;
            };
            if ancestor.dirty.contains(bubble) && (!marks_visual || ancestor.visual_bounds_dirty) {
                break;
            }
            ancestor.dirty.insert(bubble);
            if marks_visual {
                ancestor.visual_bounds_dirty = true;
            }
            cursor = ancestor.parent;
        }
        true
    }

    /// Inspect the current dirty flags on `id`.
    pub fn dirty_flags(&self, id: NodeId) -> Option<DirtyFlags> {
        Some(self.nodes.get(id)?.dirty)
    }

    /// Backing arena slot capacity currently allocated by this tree.
    pub fn node_capacity(&self) -> usize {
        self.nodes.capacity()
    }

    /// Release excess scratch buffers and reclaim trailing vacant node slots during idle periods.
    pub fn trim_idle(&mut self) {
        self.scratch.trim();
        if self.pending_damage.capacity() > self.pending_damage.len().saturating_mul(2).max(16) {
            self.pending_damage.shrink_to_fit();
        }
        if self.hovered_path.capacity() > self.hovered_path.len().saturating_mul(2).max(32) {
            self.hovered_path.shrink_to_fit();
        }
        if self.pointer_captures.capacity() > self.pointer_captures.len().saturating_mul(2).max(16)
        {
            self.pointer_captures.shrink_to_fit();
        }
        self.nodes.compact_tail();
    }
}
