//! The retained node tree and its layout/paint/event traversal.

// 0.6 keeps a single root and a simple fill layout: the root receives tight
// constraints equal to the viewport. Child layout policies arrive with the
// taffy integration in 0.7.

use kurbo::{Point, Rect, Size};
use opale_scene::Scene;

use crate::{
    Constraints, Event, EventResponse, Viewport, Widget,
    context::{EventCx, LayoutCx, PaintCx},
};

/// A stable identifier for a node in the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WidgetId(u64);

impl WidgetId {
    /// Create an identifier.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw identifier.
    pub const fn get(self) -> u64 {
        self.0
    }
}

struct Node {
    id: WidgetId,
    widget: Box<dyn Widget>,
    children: Vec<Node>,
    rect: Rect,
}

impl Node {
    fn new(widget: Box<dyn Widget>, id: WidgetId) -> Self {
        Self {
            id,
            widget,
            children: Vec::new(),
            rect: Rect::ZERO,
        }
    }
}

/// The retained widget tree.
pub struct Tree {
    root: Node,
    next_id: u64,
}

impl Tree {
    /// Create a tree with `root` as its only node.
    pub fn new(root: impl Widget + 'static) -> Self {
        Self::from_boxed(Box::new(root))
    }

    /// Create a tree from an already type-erased root.
    pub fn from_boxed(root: Box<dyn Widget>) -> Self {
        Self {
            root: Node::new(root, WidgetId::new(1)),
            next_id: 2,
        }
    }

    /// The root node identifier.
    pub fn root_id(&self) -> WidgetId {
        self.root.id
    }

    /// The root rectangle after the last layout pass.
    pub fn root_rect(&self) -> Rect {
        self.root.rect
    }

    /// Lay out the root against the viewport.
    ///
    /// The root gets tight constraints equal to the logical viewport size, so
    /// it fills the window.
    pub fn layout(&mut self, viewport: Viewport) -> Size {
        let constraints = Constraints::tight(viewport.logical_size());
        let mut cx = LayoutCx::new(&viewport);
        let size = self.root.widget.layout(&mut cx, constraints);
        self.root.rect = Rect::from_origin_size(Point::ZERO, size);
        size
    }

    /// Paint the tree into `scene`.
    pub fn paint(&mut self, scene: &mut Scene) {
        paint_node(&mut self.root, scene);
    }

    /// Dispatch an event to the tree.
    pub fn event(
        &mut self,
        viewport: Viewport,
        notifier: &crate::Notifier,
        event: &Event,
    ) -> EventResponse {
        let mut cx = EventCx::new(&viewport, notifier);
        event_node(&mut self.root, &mut cx, event)
    }

    // 预留给 0.7: 子节点和布局策略接入后使用.
    #[allow(dead_code)]
    fn next_id(&mut self) -> WidgetId {
        let id = WidgetId::new(self.next_id);
        self.next_id += 1;
        id
    }
}

// 递归绘制; 0.6 的树只有根节点, 但遍历已经按子节点写好.
fn paint_node(node: &mut Node, scene: &mut Scene) {
    {
        let mut cx = PaintCx::new(scene, node.rect);
        node.widget.paint(&mut cx);
    }

    for child in &mut node.children {
        paint_node(child, scene);
    }
}

// 递归分发; 0.6 只有根节点会收到事件.
fn event_node(node: &mut Node, cx: &mut EventCx<'_>, event: &Event) -> EventResponse {
    let response = node.widget.event(cx, event);
    for child in &mut node.children {
        let child_response = event_node(child, cx, event);
        if child_response.is_handled() {
            return child_response;
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clear, Color, Notifier, NotifierBackend, PhysicalSize};

    struct NoopNotifier;

    impl NotifierBackend for NoopNotifier {
        fn request_redraw(&self) {}
    }

    #[test]
    fn clear_fills_the_viewport() {
        let mut tree = Tree::new(Clear::new(Color::from_rgb8(10, 20, 30)));
        let viewport = Viewport::new(PhysicalSize::new(200, 100), 2.0);

        let size = tree.layout(viewport);

        assert_eq!(size, Size::new(100.0, 50.0));
        assert_eq!(
            tree.root_rect(),
            Rect::from_origin_size(Point::ZERO, Size::new(100.0, 50.0))
        );
    }

    #[test]
    fn clear_paints_one_filled_rectangle() {
        let mut tree = Tree::new(Clear::new(Color::from_rgb8(10, 20, 30)));
        tree.layout(Viewport::new(PhysicalSize::new(100, 100), 1.0));

        let mut scene = Scene::new();
        tree.paint(&mut scene);

        assert_eq!(scene.ops().len(), 1);
    }

    #[test]
    fn events_reach_the_root_widget() {
        struct Handler;

        impl Widget for Handler {
            fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
                constraints.max()
            }

            fn event(&mut self, _cx: &mut EventCx<'_>, _event: &Event) -> EventResponse {
                EventResponse::handled()
            }
        }

        let mut tree = Tree::new(Handler);
        let viewport = Viewport::new(PhysicalSize::new(100, 100), 1.0);
        let notifier = Notifier::new(NoopNotifier);

        let response = tree.event(viewport, &notifier, &Event::CloseRequested);

        assert!(response.is_handled());
    }
}
