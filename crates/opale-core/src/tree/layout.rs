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
        if let Some(node) = self.nodes.get_mut(id) {
            node.origin = origin;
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
        // 单栈迭代同步世界坐标, 消除每节点递归调用与 children Vec 克隆.
        let mut stack = vec![(root, Point::ZERO)];
        while let Some((id, parent_world)) = stack.pop() {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let world = Point::new(
                parent_world.x + node.origin.x,
                parent_world.y + node.origin.y,
            );
            node.world_origin = world;
            for &child in node.children.iter().rev() {
                stack.push((child, world));
            }
        }
    }
}
