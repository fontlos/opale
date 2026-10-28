//! Flat generational-arena retained UI tree with incremental layout and 3-phase event routing.

use std::collections::HashMap;
use std::sync::Arc;

use kurbo::{Affine, Point, Rect, Size};
use opale_platform::{
    ElementState, HostCommand, LogicalKey, NamedKey, PlatformEvent, PointerId, PointerType,
    Viewport, WindowId,
};
use opale_scene::{Scene, SceneFragment};

use crate::{
    BoxConstraints, DirtyFlags, EventPhase, NodeId, PatchQueue, Semantics, TreePatch, UiEvent,
    Widget,
    arena::Arena,
    context::{EventCx, LayoutCx, PaintCx},
};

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
    semantics: Semantics,
    cached_fragment: Option<Arc<SceneFragment>>,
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
            semantics: Semantics::default(),
            cached_fragment: None,
        }
    }

    fn world_rect(&self) -> Rect {
        Rect::from_origin_size(self.world_origin, self.size)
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

    /// The currently focused node, if any.
    pub const fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    /// The node currently capturing events for `pointer`, if any.
    pub fn pointer_capture(&self, pointer: PointerId) -> Option<NodeId> {
        self.pointer_captures.get(&pointer).copied()
    }

    /// The root-to-leaf path currently hovered by the primary pointer.
    pub fn hovered_path(&self) -> &[NodeId] {
        &self.hovered_path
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
            DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::A11Y,
        );
        Some(child_id)
    }

    /// Allocate a detached node not yet attached to any parent (useful for dynamic lists).
    pub fn create_detached(&mut self, widget: Box<dyn Widget>) -> NodeId {
        self.nodes.insert(Node::new(None, widget))
    }

    /// Replace `parent`'s ordered children with `children`, updating parent links and dirty flags.
    ///
    /// Existing nodes omitted from `children` are detached (call [`remove_subtree`](Self::remove_subtree)
    /// to free dropped branches). Returns `false` if `parent` is not live.
    pub fn set_children(&mut self, parent: NodeId, children: Vec<NodeId>) -> bool {
        if !self.nodes.contains(parent) {
            return false;
        }
        let valid_children: Vec<NodeId> = children
            .into_iter()
            .filter(|&id| id != parent && id != self.root && self.nodes.contains(id))
            .collect();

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
            }
        }

        for &child in &valid_children {
            if let Some(prev_parent) = self.nodes.get(child).and_then(|n| n.parent)
                && prev_parent != parent
                && let Some(prev_node) = self.nodes.get_mut(prev_parent)
            {
                prev_node.children.retain(|&c| c != child);
            }
            if let Some(child_node) = self.nodes.get_mut(child) {
                child_node.parent = Some(parent);
            }
        }

        if let Some(parent_node) = self.nodes.get_mut(parent) {
            parent_node.children = valid_children;
        }
        self.mark_dirty(
            parent,
            DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::A11Y,
        );
        true
    }

    /// Inspect accessibility [`Semantics`] attached to `id`.
    pub fn semantics(&self, id: NodeId) -> Option<&Semantics> {
        Some(&self.nodes.get(id)?.semantics)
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
                TreePatch::ReplaceChildren { parent, children } => {
                    if self.set_children(parent, children) {
                        touched |= DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::A11Y;
                    }
                }
                TreePatch::RemoveSubtree { node } => {
                    if self.remove_subtree(node) {
                        touched |= DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::A11Y;
                    }
                }
                TreePatch::MarkDirty { node, flags } => {
                    if self.nodes.contains(node) {
                        self.mark_dirty(node, flags);
                        touched |= flags;
                    }
                }
                TreePatch::MutateTree(mutator) => {
                    mutator(self);
                    touched |= DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::A11Y;
                }
            }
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

        let mut stack = vec![id];
        while let Some(current) = stack.pop() {
            if let Some(node) = self.nodes.remove(current) {
                if self.focused == Some(current) {
                    self.focused = None;
                }
                self.pointer_captures
                    .retain(|_, &mut target| target != current);
                self.hovered_path.retain(|&hovered| hovered != current);
                stack.extend(node.children);
            }
        }

        if let Some(parent_id) = parent {
            self.mark_dirty(
                parent_id,
                DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::A11Y,
            );
        }
        true
    }

    /// Mark `id` with `flags` and bubble `SUBTREE_*` bits up to the root.
    pub fn mark_dirty(&mut self, id: NodeId, flags: DirtyFlags) {
        if flags.is_empty() {
            return;
        }
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        node.dirty.insert(flags);

        let bubble = flags.subtree_bubble();
        if bubble.is_empty() {
            return;
        }

        let mut cursor = node.parent;
        while let Some(ancestor_id) = cursor {
            let Some(ancestor) = self.nodes.get_mut(ancestor_id) else {
                break;
            };
            // 若祖先已具备全部待冒泡脏位, 提前剪枝停止向上遍历.
            if ancestor.dirty.contains(bubble) {
                break;
            }
            ancestor.dirty.insert(bubble);
            cursor = ancestor.parent;
        }
    }

    /// Inspect the current dirty flags on `id`.
    pub fn dirty_flags(&self, id: NodeId) -> Option<DirtyFlags> {
        Some(self.nodes.get(id)?.dirty)
    }

    /// Lay out the tree against `viewport` using incremental constraint caching.
    pub fn layout(&mut self, viewport: Viewport) -> Size {
        let root_bc = BoxConstraints::tight(viewport.logical_size());
        let root_size = self.layout_node(self.root, root_bc, &viewport);
        self.sync_world_origins(self.root, Point::ZERO);
        root_size
    }

    /// The root node's rectangle in logical window coordinates.
    pub fn root_rect(&self) -> Rect {
        self.rect(self.root).unwrap_or(Rect::ZERO)
    }

    /// Look up `id`'s rectangle in logical window coordinates after layout.
    pub fn rect(&self, id: NodeId) -> Option<Rect> {
        Some(self.nodes.get(id)?.world_rect())
    }

    /// Look up `id`'s rectangle relative to its parent's top-left corner.
    pub fn relative_rect(&self, id: NodeId) -> Option<Rect> {
        let node = self.nodes.get(id)?;
        Some(Rect::from_origin_size(node.origin, node.size))
    }

    /// Find the deepest front-most node at `point` (logical window coordinates),
    /// respecting Z-order (later siblings on top) and container clip rects.
    pub fn hit_test(&self, point: Point) -> Option<NodeId> {
        self.hit_test_node(self.root, point)
    }

    /// Move keyboard focus to `target`, synthesizing `FocusOut` and `FocusIn` events.
    pub fn set_focus(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        target: Option<NodeId>,
        commands: &mut Vec<HostCommand>,
    ) {
        let next = target.filter(|&id| self.nodes.contains(id));
        if self.focused == next {
            return;
        }
        let previous = self.focused;
        self.focused = next;

        if let Some(old_id) = previous {
            self.deliver_single(
                window_id,
                viewport,
                old_id,
                old_id,
                EventPhase::Target,
                &UiEvent::FocusOut,
                commands,
            );
        }
        if let Some(new_id) = next {
            self.deliver_single(
                window_id,
                viewport,
                new_id,
                new_id,
                EventPhase::Target,
                &UiEvent::FocusIn,
                commands,
            );
        }
    }

    /// Advance focus to the next (`forward = true`) or previous (`forward = false`) focusable node.
    pub fn move_focus(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        forward: bool,
        commands: &mut Vec<HostCommand>,
    ) -> Option<NodeId> {
        let mut focusables = Vec::new();
        self.collect_focusables(self.root, &mut focusables);
        if focusables.is_empty() {
            return None;
        }

        let next = match self
            .focused
            .and_then(|cur| focusables.iter().position(|&id| id == cur))
        {
            Some(idx) if forward => focusables[(idx + 1) % focusables.len()],
            Some(idx) => focusables[(idx + focusables.len() - 1) % focusables.len()],
            None if forward => focusables[0],
            None => focusables[focusables.len() - 1],
        };

        self.set_focus(window_id, viewport, Some(next), commands);
        Some(next)
    }

    /// Dispatch a normalized [`PlatformEvent`] through hit-testing, capture, focus,
    /// hover synthesis, and Capture -> Target -> Bubble propagation.
    ///
    /// Returns `true` if any widget marked the event handled.
    pub fn dispatch_event(
        &mut self,
        window_id: WindowId,
        viewport: Viewport,
        event: &PlatformEvent,
        commands: &mut Vec<HostCommand>,
    ) -> bool {
        match event {
            PlatformEvent::PointerMove {
                pointer,
                pointer_type,
                position,
                modifiers,
                ..
            } => {
                let target = self
                    .pointer_captures
                    .get(pointer)
                    .copied()
                    .filter(|&id| self.nodes.contains(id))
                    .or_else(|| self.hit_test(*position));

                if *pointer == PointerId::PRIMARY {
                    self.update_hover_path(
                        window_id,
                        &viewport,
                        *pointer,
                        *pointer_type,
                        target,
                        commands,
                    );
                }

                let Some(target) = target else {
                    return false;
                };
                let ui_event = UiEvent::PointerMove {
                    pointer: *pointer,
                    pointer_type: *pointer_type,
                    position: *position,
                    modifiers: *modifiers,
                };
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            PlatformEvent::PointerDown {
                pointer,
                pointer_type,
                button,
                position,
                modifiers,
                ..
            } => {
                let target = self
                    .pointer_captures
                    .get(pointer)
                    .copied()
                    .filter(|&id| self.nodes.contains(id))
                    .or_else(|| self.hit_test(*position));
                let Some(target) = target else {
                    return false;
                };
                let ui_event = UiEvent::PointerDown {
                    pointer: *pointer,
                    pointer_type: *pointer_type,
                    button: *button,
                    position: *position,
                    modifiers: *modifiers,
                };
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            PlatformEvent::PointerUp {
                pointer,
                pointer_type,
                button,
                position,
                modifiers,
                ..
            } => {
                let target = self
                    .pointer_captures
                    .get(pointer)
                    .copied()
                    .filter(|&id| self.nodes.contains(id))
                    .or_else(|| self.hit_test(*position));
                let handled = if let Some(target) = target {
                    let ui_event = UiEvent::PointerUp {
                        pointer: *pointer,
                        pointer_type: *pointer_type,
                        button: *button,
                        position: *position,
                        modifiers: *modifiers,
                    };
                    self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
                } else {
                    false
                };
                // 抬起后自动释放该指针捕获, 防止出现永久卡死捕获状态.
                self.pointer_captures.remove(pointer);
                handled
            }
            PlatformEvent::PointerLeave {
                pointer,
                pointer_type,
                ..
            } => {
                if *pointer == PointerId::PRIMARY {
                    self.update_hover_path(
                        window_id,
                        &viewport,
                        *pointer,
                        *pointer_type,
                        None,
                        commands,
                    );
                }
                false
            }
            PlatformEvent::Scroll {
                position,
                delta,
                modifiers,
                ..
            } => {
                let Some(target) = self.hit_test(*position) else {
                    return false;
                };
                let ui_event = UiEvent::Scroll {
                    position: *position,
                    delta: *delta,
                    modifiers: *modifiers,
                };
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            PlatformEvent::PinchZoom {
                position,
                delta,
                modifiers,
                ..
            } => {
                let Some(target) = self.hit_test(*position) else {
                    return false;
                };
                let ui_event = UiEvent::PinchZoom {
                    position: *position,
                    delta: *delta,
                    modifiers: *modifiers,
                };
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            PlatformEvent::KeyInput {
                event: key_event, ..
            } => {
                let target = self
                    .focused
                    .filter(|&id| self.nodes.contains(id))
                    .unwrap_or(self.root);
                let ui_event = UiEvent::KeyInput(key_event.clone());
                let handled =
                    self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands);

                // 未被组件消费的 Tab / Shift+Tab 自动触发焦点切换.
                if !handled
                    && key_event.state == ElementState::Pressed
                    && key_event.logical_key == LogicalKey::Named(NamedKey::Tab)
                    && !key_event.modifiers.control
                    && !key_event.modifiers.alt
                    && !key_event.modifiers.meta
                {
                    let forward = !key_event.modifiers.shift;
                    return self
                        .move_focus(window_id, &viewport, forward, commands)
                        .is_some();
                }
                handled
            }
            PlatformEvent::Ime { event: ime, .. } => {
                let target = self
                    .focused
                    .filter(|&id| self.nodes.contains(id))
                    .unwrap_or(self.root);
                let ui_event = UiEvent::Ime(ime.clone());
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            PlatformEvent::WindowFocused { focused, .. } => {
                let ui_event = UiEvent::WindowFocused(*focused);
                let target = self
                    .focused
                    .filter(|&id| self.nodes.contains(id))
                    .unwrap_or(self.root);
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            _ => false,
        }
    }

    /// Record the tree's drawing commands into `scene`, reusing cached [`SceneFragment`]s
    /// for subtrees without `PAINT` or `SUBTREE_PAINT` dirty flags.
    pub fn paint(&mut self, scene: &mut Scene) {
        let root_fragment = self.paint_subtree_fragment(self.root);
        let root_origin = self
            .nodes
            .get(self.root)
            .map_or(Point::ZERO, |node| node.origin);
        if root_origin != Point::ZERO {
            scene.push_transform(Affine::translate((root_origin.x, root_origin.y)));
            scene.include_fragment(root_fragment);
            scene.pop_transform();
        } else {
            scene.include_fragment(root_fragment);
        }
    }

    pub(crate) fn layout_node(
        &mut self,
        id: NodeId,
        bc: BoxConstraints,
        viewport: &Viewport,
    ) -> Size {
        let Some(node) = self.nodes.get(id) else {
            return Size::ZERO;
        };

        // 增量布局缓存命中: 节点与子树均未标布局脏且输入约束一致, O(1) 跳过整棵子树.
        let needs_layout = node
            .dirty
            .intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT);
        if !needs_layout && node.last_constraints == Some(bc) {
            return node.size;
        }

        let Some(mut widget) = self.nodes.get_mut(id).and_then(|n| n.widget.take()) else {
            return Size::ZERO;
        };

        let size = {
            let mut cx = LayoutCx::new(self, id, viewport);
            widget.layout(&mut cx, bc)
        };
        let clamped = bc.constrain(size);

        if let Some(node) = self.nodes.get_mut(id) {
            let size_changed = node.size != clamped;
            node.widget = Some(widget);
            node.last_constraints = Some(bc);
            node.size = clamped;
            node.dirty
                .remove(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT);
            if size_changed {
                node.cached_fragment = None;
                self.mark_dirty(id, DirtyFlags::PAINT);
            }
        }

        clamped
    }

    pub(crate) fn set_relative_origin(&mut self, id: NodeId, origin: Point) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.origin = origin;
        }
    }

    pub(crate) fn node_size(&self, id: NodeId) -> Size {
        self.nodes.get(id).map_or(Size::ZERO, |node| node.size)
    }

    pub(crate) fn node_flex_factor(&self, id: NodeId) -> f64 {
        self.nodes
            .get(id)
            .and_then(|node| node.widget.as_deref())
            .map_or(0.0, Widget::flex_factor)
    }

    fn hit_test_node(&self, id: NodeId, point: Point) -> Option<NodeId> {
        let node = self.nodes.get(id)?;
        let bounds = node.world_rect();
        let widget = node.widget.as_deref()?;

        // 若容器定义了裁切矩形且落点在裁切外, 直接剪枝整棵子树.
        if let Some(clip) = widget.clip_rect(bounds)
            && !clip.contains(point)
        {
            return None;
        }

        // 按绘制逆序 (后画的在最上层) 优先检测子节点.
        for &child in node.children.iter().rev() {
            if let Some(hit) = self.hit_test_node(child, point) {
                return Some(hit);
            }
        }

        if widget.hit_test(bounds, point) {
            Some(id)
        } else {
            None
        }
    }

    fn ancestor_path(&self, target: NodeId) -> Vec<NodeId> {
        let mut path = Vec::new();
        let mut cursor = Some(target);
        while let Some(id) = cursor {
            path.push(id);
            cursor = self.nodes.get(id).and_then(|node| node.parent);
        }
        path.reverse();
        path
    }

    fn collect_focusables(&self, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.widget.as_deref().is_some_and(Widget::focusable) {
            out.push(id);
        }
        for &child in &node.children {
            self.collect_focusables(child, out);
        }
    }

    fn update_hover_path(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        pointer: PointerId,
        pointer_type: PointerType,
        target: Option<NodeId>,
        commands: &mut Vec<HostCommand>,
    ) {
        let new_path = target.map_or_else(Vec::new, |id| self.ancestor_path(id));
        if self.hovered_path == new_path {
            return;
        }

        let common_prefix = self
            .hovered_path
            .iter()
            .zip(new_path.iter())
            .take_while(|(a, b)| a == b)
            .count();

        let left: Vec<NodeId> = self.hovered_path[common_prefix..].to_vec();
        let entered: Vec<NodeId> = new_path[common_prefix..].to_vec();
        self.hovered_path = new_path;

        // 离开事件按自底向上顺序派发, 进入事件按自顶向下顺序派发.
        let leave_event = UiEvent::PointerLeave {
            pointer,
            pointer_type,
        };
        for id in left.into_iter().rev() {
            self.deliver_single(
                window_id,
                viewport,
                id,
                id,
                EventPhase::Target,
                &leave_event,
                commands,
            );
        }

        let enter_event = UiEvent::PointerEnter {
            pointer,
            pointer_type,
        };
        for id in entered {
            self.deliver_single(
                window_id,
                viewport,
                id,
                id,
                EventPhase::Target,
                &enter_event,
                commands,
            );
        }
    }

    fn dispatch_to_target(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        target: NodeId,
        event: &UiEvent,
        commands: &mut Vec<HostCommand>,
    ) -> bool {
        let path = self.ancestor_path(target);
        if path.is_empty() {
            return false;
        }

        let mut handled = false;
        let last_idx = path.len() - 1;

        // 阶段 1: Capture (根 -> target 父节点).
        for &node_id in &path[..last_idx] {
            let (node_handled, stopped) = self.deliver_single(
                window_id,
                viewport,
                node_id,
                target,
                EventPhase::Capture,
                event,
                commands,
            );
            handled |= node_handled;
            if stopped {
                return handled;
            }
        }

        // 阶段 2: Target.
        let (target_handled, stopped) = self.deliver_single(
            window_id,
            viewport,
            target,
            target,
            EventPhase::Target,
            event,
            commands,
        );
        handled |= target_handled;
        if stopped {
            return handled;
        }

        // 阶段 3: Bubble (target 父节点 -> 根).
        for &node_id in path[..last_idx].iter().rev() {
            let (node_handled, stopped) = self.deliver_single(
                window_id,
                viewport,
                node_id,
                target,
                EventPhase::Bubble,
                event,
                commands,
            );
            handled |= node_handled;
            if stopped {
                return handled;
            }
        }

        handled
    }

    #[allow(clippy::too_many_arguments)]
    fn deliver_single(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        node_id: NodeId,
        target: NodeId,
        phase: EventPhase,
        event: &UiEvent,
        commands: &mut Vec<HostCommand>,
    ) -> (bool, bool) {
        let (bounds, mut widget) = {
            let Some(node) = self.nodes.get_mut(node_id) else {
                return (false, false);
            };
            let bounds = node.world_rect();
            let Some(widget) = node.widget.take() else {
                return (false, false);
            };
            (bounds, widget)
        };

        let is_focused = self.focused == Some(node_id);
        let is_hovered = self.hovered_path.contains(&node_id);

        let mut cx = EventCx::new(
            window_id, viewport, node_id, target, phase, bounds, is_focused, is_hovered, commands,
        );
        widget.event(&mut cx, event);
        let outcome = cx.into_outcome();

        if let Some(node) = self.nodes.get_mut(node_id) {
            node.widget = Some(widget);
        }

        if !outcome.dirty.is_empty() {
            self.mark_dirty(node_id, outcome.dirty);
        }

        for (pointer, capture_target) in outcome.capture_requests {
            match capture_target {
                Some(id) => {
                    self.pointer_captures.insert(pointer, id);
                }
                None => {
                    self.pointer_captures.remove(&pointer);
                }
            }
        }

        if let Some(requested_focus) = outcome.focus_request {
            self.set_focus(window_id, viewport, requested_focus, commands);
        }

        (outcome.handled, outcome.stop_propagation)
    }

    fn sync_world_origins(&mut self, id: NodeId, parent_world: Point) {
        let (world_origin, children) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return;
            };
            let world = Point::new(
                parent_world.x + node.origin.x,
                parent_world.y + node.origin.y,
            );
            node.world_origin = world;
            (world, node.children.clone())
        };

        for child in children {
            self.sync_world_origins(child, world_origin);
        }
    }

    fn paint_subtree_fragment(&mut self, id: NodeId) -> Arc<SceneFragment> {
        let (local_bounds, mut widget, children, clip) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return Arc::new(SceneFragment::default());
            };
            // 子树绘制缓存命中: 节点与子树均未标绘制脏时直接复用局部 SceneFragment.
            let needs_paint = node
                .dirty
                .intersects(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT);
            if !needs_paint && let Some(cached) = &node.cached_fragment {
                return Arc::clone(cached);
            }

            let local_bounds = Rect::from_origin_size(Point::ZERO, node.size);
            let clip = node
                .widget
                .as_deref()
                .and_then(|w| w.clip_rect(local_bounds));
            let widget = node.widget.take();
            let children = node.children.clone();
            (local_bounds, widget, children, clip)
        };

        let mut local_scene = Scene::new();
        if let Some(w) = widget.as_mut() {
            let mut cx = PaintCx::new(&mut local_scene, local_bounds);
            w.paint(&mut cx);
        }

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = widget;
        }

        if let Some(clip_rect) = clip {
            local_scene.push_clip_rect(clip_rect);
        }

        for child in children {
            let child_origin = self.nodes.get(child).map_or(Point::ZERO, |n| n.origin);
            let child_fragment = self.paint_subtree_fragment(child);
            if child_origin != Point::ZERO {
                local_scene.push_transform(Affine::translate((child_origin.x, child_origin.y)));
                local_scene.include_fragment(child_fragment);
                local_scene.pop_transform();
            } else {
                local_scene.include_fragment(child_fragment);
            }
        }

        if clip.is_some() {
            local_scene.pop_layer();
        }

        let fragment = local_scene.into_fragment();
        if let Some(node) = self.nodes.get_mut(id) {
            node.cached_fragment = Some(Arc::clone(&fragment));
            node.dirty
                .remove(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT);
        }
        fragment
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use opale_platform::{
        CursorIcon, ImeEvent, KeyEvent, Modifiers, PhysicalKey, PhysicalSize, PointerButton,
    };
    use opale_scene::Color;

    use super::*;
    use crate::{Clip, Flex, Padding, Rectangle, SizedBox, Stack};

    fn viewport(w: u32, h: u32) -> Viewport {
        Viewport::new(PhysicalSize::new(w, h), 1.0)
    }

    fn win() -> WindowId {
        WindowId::new(1)
    }

    struct Recorder {
        name: &'static str,
        size: Option<Size>,
        focusable: bool,
        stop_on_bubble: bool,
        capture_on_down: bool,
        log: Rc<RefCell<Vec<String>>>,
    }

    impl Recorder {
        fn new(name: &'static str, log: Rc<RefCell<Vec<String>>>) -> Self {
            Self {
                name,
                size: None,
                focusable: false,
                stop_on_bubble: false,
                capture_on_down: false,
                log,
            }
        }

        fn with_size(mut self, w: f64, h: f64) -> Self {
            self.size = Some(Size::new(w, h));
            self
        }

        fn focusable(mut self) -> Self {
            self.focusable = true;
            self
        }

        fn stop_on_bubble(mut self) -> Self {
            self.stop_on_bubble = true;
            self
        }

        fn capture_on_down(mut self) -> Self {
            self.capture_on_down = true;
            self
        }
    }

    impl Widget for Recorder {
        fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            let child_bc = match self.size {
                Some(sz) => BoxConstraints::tight(bc.constrain(sz)),
                None => bc.loosen(),
            };
            let mut max_child = Size::ZERO;
            for child in cx.children() {
                let s = cx.layout_child(child, child_bc);
                cx.place_child(child, Point::ZERO);
                max_child.width = max_child.width.max(s.width);
                max_child.height = max_child.height.max(s.height);
            }
            match self.size {
                Some(sz) => bc.constrain(sz),
                None => bc.fill_or(max_child),
            }
        }

        fn focusable(&self) -> bool {
            self.focusable
        }

        fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
            let phase = match cx.phase() {
                EventPhase::Capture => "cap",
                EventPhase::Target => "tgt",
                EventPhase::Bubble => "bub",
            };
            match event {
                UiEvent::PointerDown { pointer, .. } => {
                    self.log
                        .borrow_mut()
                        .push(format!("{}:{phase}:down", self.name));
                    if self.capture_on_down && cx.phase() == EventPhase::Target {
                        cx.capture_pointer(*pointer);
                        cx.set_cursor(CursorIcon::Grabbing);
                        cx.mark_dirty(DirtyFlags::PAINT);
                    }
                    if self.stop_on_bubble && cx.phase() == EventPhase::Bubble {
                        cx.stop_propagation();
                    }
                }
                UiEvent::PointerMove { position, .. } => {
                    self.log.borrow_mut().push(format!(
                        "{}:{phase}:move({},{})",
                        self.name, position.x, position.y
                    ));
                }
                UiEvent::PointerUp { .. } => {
                    self.log
                        .borrow_mut()
                        .push(format!("{}:{phase}:up", self.name));
                }
                UiEvent::PointerEnter { .. } => {
                    self.log.borrow_mut().push(format!("{}:enter", self.name));
                }
                UiEvent::PointerLeave { .. } => {
                    self.log.borrow_mut().push(format!("{}:leave", self.name));
                }
                UiEvent::FocusIn => {
                    self.log
                        .borrow_mut()
                        .push(format!("{}:focus_in", self.name));
                }
                UiEvent::FocusOut => {
                    self.log
                        .borrow_mut()
                        .push(format!("{}:focus_out", self.name));
                }
                UiEvent::Ime(ImeEvent::Commit(text)) if cx.phase() == EventPhase::Target => {
                    self.log
                        .borrow_mut()
                        .push(format!("{}:ime:{text}", self.name));
                    cx.mark_handled();
                }
                _ => {}
            }
        }
    }

    #[test]
    fn hit_test_respects_z_order_clip_and_transparent_layout_containers() {
        let mut tree = UiTree::new(Stack::new());
        let root = tree.root_id();

        let back = tree
            .add_child(root, Rectangle::new(Color::BLACK).with_size(100.0, 100.0))
            .expect("root exists");
        let pad = tree
            .add_child(root, Padding::all(20.0))
            .expect("root exists");
        let clip_box = tree.add_child(pad, Clip::new()).expect("pad exists");
        let clip_size = tree
            .add_child(clip_box, SizedBox::exact(30.0, 30.0))
            .expect("clip exists");
        let front = tree
            .add_child(
                clip_size,
                Rectangle::new(Color::WHITE).with_size(60.0, 60.0),
            )
            .expect("sized exists");

        tree.layout(viewport(100, 100));

        // (30, 30) 落在前层裁切区 [20..50, 20..50] 内 -> 命中前层 front.
        assert_eq!(tree.hit_test(Point::new(30.0, 30.0)), Some(front));
        // (5, 5) 落在透明 Padding 空白处 -> 穿透并命中底层 back.
        assert_eq!(tree.hit_test(Point::new(5.0, 5.0)), Some(back));
        // (55, 55) 在 front 原始尺寸外且被 Clip 裁切 -> 穿透命中底层 back.
        assert_eq!(tree.hit_test(Point::new(55.0, 55.0)), Some(back));
    }

    #[test]
    fn three_phase_capture_target_bubble_and_stop_propagation() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut tree = UiTree::new(Recorder::new("root", Rc::clone(&log)));
        let mid = tree
            .add_child(
                tree.root_id(),
                Recorder::new("mid", Rc::clone(&log)).stop_on_bubble(),
            )
            .expect("root exists");
        let _leaf = tree
            .add_child(
                mid,
                Recorder::new("leaf", Rc::clone(&log)).with_size(50.0, 50.0),
            )
            .expect("mid exists");

        let vp = viewport(100, 100);
        tree.layout(vp);

        let mut commands = Vec::new();
        let down = PlatformEvent::PointerDown {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(10.0, 10.0),
            modifiers: Modifiers::default(),
        };
        let handled = tree.dispatch_event(win(), vp, &down, &mut commands);

        assert!(handled);
        // root:bub:down 因 mid 在冒泡期 stop_propagation 被阻断.
        assert_eq!(
            *log.borrow(),
            vec![
                "root:cap:down",
                "mid:cap:down",
                "leaf:tgt:down",
                "mid:bub:down"
            ]
        );
    }

    #[test]
    fn hover_synthesis_and_pointer_capture_work_end_to_end() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut tree = UiTree::new(Flex::row());
        let left = tree
            .add_child(
                tree.root_id(),
                Recorder::new("left", Rc::clone(&log))
                    .with_size(40.0, 40.0)
                    .capture_on_down(),
            )
            .expect("root exists");
        let _right = tree
            .add_child(
                tree.root_id(),
                Recorder::new("right", Rc::clone(&log)).with_size(40.0, 40.0),
            )
            .expect("root exists");

        let vp = viewport(100, 100);
        tree.layout(vp);
        let mut commands = Vec::new();

        // 移入 left -> 合成 left:enter.
        tree.dispatch_event(
            win(),
            vp,
            &PlatformEvent::PointerMove {
                window: win(),
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                position: Point::new(10.0, 10.0),
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
        assert!(log.borrow().contains(&"left:enter".to_owned()));

        // 按下 left 并捕获指针 -> 产生 SetCursor 与 RequestRedraw 命令.
        log.borrow_mut().clear();
        tree.dispatch_event(
            win(),
            vp,
            &PlatformEvent::PointerDown {
                window: win(),
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(10.0, 10.0),
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
        assert_eq!(tree.pointer_capture(PointerId::PRIMARY), Some(left));
        assert!(commands.contains(&HostCommand::SetCursor {
            window: win(),
            cursor: CursorIcon::Grabbing,
        }));
        assert!(commands.contains(&HostCommand::RequestRedraw(win())));

        // 拖拽到窗口远端 (90, 90) 仍路由到被捕获的 left.
        log.borrow_mut().clear();
        tree.dispatch_event(
            win(),
            vp,
            &PlatformEvent::PointerMove {
                window: win(),
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                position: Point::new(90.0, 90.0),
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
        assert_eq!(*log.borrow(), vec!["left:tgt:move(90,90)"]);

        // 抬起指针后自动释放捕获.
        tree.dispatch_event(
            win(),
            vp,
            &PlatformEvent::PointerUp {
                window: win(),
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(90.0, 90.0),
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
        assert_eq!(tree.pointer_capture(PointerId::PRIMARY), None);
    }

    #[test]
    fn tab_focus_traversal_and_ime_delivery_to_focused_node() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut tree = UiTree::new(Flex::row());
        let first = tree
            .add_child(
                tree.root_id(),
                Recorder::new("first", Rc::clone(&log))
                    .with_size(40.0, 20.0)
                    .focusable(),
            )
            .expect("root exists");
        let second = tree
            .add_child(
                tree.root_id(),
                Recorder::new("second", Rc::clone(&log))
                    .with_size(40.0, 20.0)
                    .focusable(),
            )
            .expect("root exists");

        let vp = viewport(100, 100);
        tree.layout(vp);
        let mut commands = Vec::new();

        let tab_press = PlatformEvent::KeyInput {
            window: win(),
            event: KeyEvent {
                logical_key: LogicalKey::Named(NamedKey::Tab),
                physical_key: PhysicalKey::Tab,
                state: ElementState::Pressed,
                repeat: false,
                modifiers: Modifiers::default(),
                text: None,
            },
        };

        assert!(tree.dispatch_event(win(), vp, &tab_press, &mut commands));
        assert_eq!(tree.focused(), Some(first));

        assert!(tree.dispatch_event(win(), vp, &tab_press, &mut commands));
        assert_eq!(tree.focused(), Some(second));

        // IME 提交定向送到当前焦点 second.
        let ime = PlatformEvent::Ime {
            window: win(),
            event: ImeEvent::Commit("测试".to_owned()),
        };
        assert!(tree.dispatch_event(win(), vp, &ime, &mut commands));

        assert_eq!(
            *log.borrow(),
            vec![
                "first:focus_in",
                "first:focus_out",
                "second:focus_in",
                "second:ime:测试",
            ]
        );
    }
}
