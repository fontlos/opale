//! Incremental `BoxConstraints` layout pass and geometry queries for [`UiTree`].

use kurbo::{Point, Rect, Size};
use opale_platform::Viewport;

use super::{DirtyFlags, UiTree};
use crate::NodeId;
use crate::context::LayoutCx;
use crate::layout::BoxConstraints;

impl UiTree {
    /// Lay out the tree against `viewport` using incremental constraint caching.
    pub fn layout(&mut self, viewport: Viewport) -> Size {
        let root_bc = BoxConstraints::tight(viewport.logical_size());
        let (root_size, did_layout) = self.layout_node_tracked(self.root, root_bc, &viewport);
        // 仅在实际发生布局重算时同步世界坐标, O(1) 缓存命中帧零遍历开销.
        if did_layout {
            self.sync_world_origins(self.root);
        }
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

    pub(crate) fn layout_node(
        &mut self,
        id: NodeId,
        bc: BoxConstraints,
        viewport: &Viewport,
    ) -> Size {
        self.layout_node_tracked(id, bc, viewport).0
    }

    fn layout_node_tracked(
        &mut self,
        id: NodeId,
        bc: BoxConstraints,
        viewport: &Viewport,
    ) -> (Size, bool) {
        let Some(node) = self.nodes.get(id) else {
            return (Size::ZERO, false);
        };

        // 增量布局缓存命中: 节点与子树均未标布局脏且输入约束一致, O(1) 跳过整棵子树.
        let needs_layout = node
            .dirty
            .intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT);
        if !needs_layout && node.last_constraints == Some(bc) {
            return (node.size, false);
        }

        let Some(mut widget) = self.nodes.get_mut(id).and_then(|n| n.widget.take()) else {
            return (Size::ZERO, false);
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
            node.needs_world_sync = true;
            node.dirty
                .remove(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT);
            if size_changed {
                node.cached_fragment = None;
                self.mark_dirty(id, DirtyFlags::PAINT);
            }
        }

        (clamped, true)
    }

    pub(crate) fn set_relative_origin(&mut self, id: NodeId, origin: Point) {
        let parent = {
            let Some(node) = self.nodes.get_mut(id) else {
                return;
            };
            if node.origin == origin {
                return;
            }
            node.origin = origin;
            node.needs_world_sync = true;
            node.parent
        };
        // 子节点位置变化时, 父节点缓存的 SceneFragment 中烘焙了旧平移量, 需标 SUBTREE_PAINT 重组父片段 (子片段仍可 O(1) 复用).
        if let Some(parent_id) = parent {
            self.mark_dirty(parent_id, DirtyFlags::SUBTREE_PAINT);
        }
    }

    pub(crate) fn node_size(&self, id: NodeId) -> Size {
        self.nodes.get(id).map_or(Size::ZERO, |node| node.size)
    }

    pub(crate) fn node_flex_factor(&self, id: NodeId) -> f64 {
        let mut cursor = id;
        loop {
            let Some(node) = self.nodes.get(cursor) else {
                return 0.0;
            };
            let Some(widget) = node.widget.as_deref() else {
                return 0.0;
            };
            let flex = widget.flex_factor();
            if flex > 0.0 {
                return flex;
            }
            // 对 Opacity / Visibility / Clip 等单子节点透明包装器透传内部 flex 权重.
            if widget.forwards_flex() && node.children.len() == 1 {
                cursor = node.children[0];
                continue;
            }
            return 0.0;
        }
    }

    fn sync_world_origins(&mut self, root: NodeId) {
        // 复用持久化单栈迭代增量同步世界坐标: 跳过未重排且继承原点未变的干净子树, 稳态零堆分配.
        self.scratch.world_sync.clear();
        self.scratch.world_sync.push((root, Point::ZERO, false));
        while let Some((id, parent_world, force_descendants)) = self.scratch.world_sync.pop() {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let world = Point::new(
                parent_world.x + node.origin.x,
                parent_world.y + node.origin.y,
            );
            let moved = node.world_origin != world;
            let was_dirty = node.needs_world_sync;
            if !force_descendants && !moved && !was_dirty {
                continue;
            }
            node.world_origin = world;
            node.needs_world_sync = false;
            let propagate = force_descendants || moved;
            for &child in node.children.iter().rev() {
                self.scratch.world_sync.push((child, world, propagate));
            }
        }
    }
}
