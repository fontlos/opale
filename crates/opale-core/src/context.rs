//! Scoped contexts passed to widgets during layout, painting, and event dispatch.

use kurbo::{Point, Rect, Size};
use opale_scene::Scene;

use crate::{BoxConstraints, NodeId, Notifier, UiTree, Viewport};

/// Context available while a widget computes its layout and places its children.
pub struct LayoutCx<'a> {
    tree: &'a mut UiTree,
    node_id: NodeId,
    viewport: &'a Viewport,
}

impl<'a> LayoutCx<'a> {
    pub(crate) fn new(tree: &'a mut UiTree, node_id: NodeId, viewport: &'a Viewport) -> Self {
        Self {
            tree,
            node_id,
            viewport,
        }
    }

    /// The window viewport for this layout pass.
    pub fn viewport(&self) -> &Viewport {
        self.viewport
    }

    /// The identifier of the widget currently being laid out.
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// Snapshot of this node's direct child identifiers in visual order.
    pub fn children(&self) -> Vec<NodeId> {
        self.tree
            .children(self.node_id)
            .map(ToOwned::to_owned)
            .unwrap_or_default()
    }

    /// Query the flex grow factor reported by a direct child widget.
    pub fn child_flex(&self, child: NodeId) -> f64 {
        self.tree.node_flex_factor(child)
    }

    /// Lay out a child under `bc`, returning its cached size in O(1) if clean and unchanged.
    pub fn layout_child(&mut self, child: NodeId, bc: BoxConstraints) -> Size {
        self.tree.layout_node(child, bc, self.viewport)
    }

    /// Position a child relative to this node's top-left corner.
    pub fn place_child(&mut self, child: NodeId, origin: Point) {
        self.tree.set_relative_origin(child, origin);
    }

    /// Read the last computed size of `child`.
    pub fn child_size(&self, child: NodeId) -> Size {
        self.tree.node_size(child)
    }
}

/// Context available while a widget records drawing operations into a [`Scene`].
pub struct PaintCx<'a> {
    scene: &'a mut Scene,
    bounds: Rect,
}

impl<'a> PaintCx<'a> {
    pub(crate) fn new(scene: &'a mut Scene, bounds: Rect) -> Self {
        Self { scene, bounds }
    }

    /// The scene being built for the current frame.
    pub fn scene(&mut self) -> &mut Scene {
        self.scene
    }

    /// The widget's laid-out rectangle in logical window coordinates.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
}

/// Context available while a widget handles an event.
pub struct EventCx<'a> {
    viewport: &'a Viewport,
    notifier: &'a Notifier,
}

impl<'a> EventCx<'a> {
    pub(crate) fn new(viewport: &'a Viewport, notifier: &'a Notifier) -> Self {
        Self { viewport, notifier }
    }

    /// The current window viewport.
    pub fn viewport(&self) -> &Viewport {
        self.viewport
    }

    /// The notifier for requesting a redraw from this window.
    pub fn notifier(&self) -> &Notifier {
        self.notifier
    }
}
