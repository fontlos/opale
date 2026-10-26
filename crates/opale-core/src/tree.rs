//! Flat generational-arena retained UI tree with incremental native layout.

use kurbo::{Point, Rect, Size};
use opale_scene::Scene;

use crate::{
    BoxConstraints, DirtyFlags, Event, EventResponse, NodeId, Notifier, Viewport, Widget,
    arena::Arena,
    context::{EventCx, LayoutCx, PaintCx},
};

struct Node {
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    // 采用安全的 take-and-restore 机制在 layout/paint/event 期间将 &mut UiTree 交给上下文,
    // 无需 RefCell 也无需 unsafe.
    widget: Option<Box<dyn Widget>>,
    dirty: DirtyFlags,
    last_constraints: Option<BoxConstraints>,
    size: Size,
    origin: Point,
    world_origin: Point,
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
        }
    }
}

/// The retained node tree backed by a generational arena.
pub struct UiTree {
    nodes: Arena<Node>,
    root: NodeId,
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

    /// Remove `id` and its entire subtree, returning `false` if `id` is missing or is the root.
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
        let node = self.nodes.get(id)?;
        Some(Rect::from_origin_size(node.world_origin, node.size))
    }

    /// Look up `id`'s rectangle relative to its parent's top-left corner.
    pub fn relative_rect(&self, id: NodeId) -> Option<Rect> {
        let node = self.nodes.get(id)?;
        Some(Rect::from_origin_size(node.origin, node.size))
    }

    /// Record the tree's drawing commands into `scene` in pre-order.
    pub fn paint(&mut self, scene: &mut Scene) {
        self.paint_node(self.root, scene);
    }

    /// Dispatch a legacy core event across the tree.
    // TODO(Batch 6b): 替换为 Z-order HitTest + Focus/Capture + 三阶段事件路由.
    pub fn event(
        &mut self,
        viewport: Viewport,
        notifier: &Notifier,
        event: &Event,
    ) -> EventResponse {
        let mut cx = EventCx::new(&viewport, notifier);
        self.event_node(self.root, &mut cx, event)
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
            node.widget = Some(widget);
            node.last_constraints = Some(bc);
            node.size = clamped;
            node.dirty
                .remove(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT);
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

    fn paint_node(&mut self, id: NodeId, scene: &mut Scene) {
        let (bounds, mut widget, children) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return;
            };
            let bounds = Rect::from_origin_size(node.world_origin, node.size);
            let widget = node.widget.take();
            let children = node.children.clone();
            (bounds, widget, children)
        };

        if let Some(w) = widget.as_mut() {
            let mut cx = PaintCx::new(scene, bounds);
            w.paint(&mut cx);
        }

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = widget;
            node.dirty
                .remove(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT);
        }

        for child in children {
            self.paint_node(child, scene);
        }
    }

    fn event_node(&mut self, id: NodeId, cx: &mut EventCx<'_>, event: &Event) -> EventResponse {
        let (mut widget, children) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return EventResponse::ignored();
            };
            (node.widget.take(), node.children.clone())
        };

        let response = widget
            .as_mut()
            .map_or(EventResponse::ignored(), |w| w.event(cx, event));

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = widget;
        }

        for child in children {
            let child_response = self.event_node(child, cx, event);
            if child_response.is_handled() {
                return child_response;
            }
        }
        response
    }
}
