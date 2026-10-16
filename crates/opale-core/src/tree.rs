//! The retained node tree and its layout/paint/event traversal.

use std::collections::HashMap;

use kurbo::{Point, Rect, Size};
use opale_scene::Scene;
use taffy::{NodeId, TaffyTree};

use crate::{
    Event, EventResponse, LayoutStyle, Viewport, Widget,
    context::{EventCx, PaintCx},
    layout,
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
    style: LayoutStyle,
    rect: Rect,
}

impl Node {
    fn new(widget: Box<dyn Widget>, id: WidgetId, style: LayoutStyle) -> Self {
        Self {
            id,
            widget,
            children: Vec::new(),
            style,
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
    ///
    /// The root fills the viewport by default; use [`Tree::with_root_style`] to
    /// change that.
    pub fn new(root: impl Widget + 'static) -> Self {
        Self::from_boxed(Box::new(root))
    }

    /// Create a tree from an already type-erased root.
    pub fn from_boxed(root: Box<dyn Widget>) -> Self {
        Self {
            root: Node::new(root, WidgetId::new(1), LayoutStyle::fill()),
            next_id: 2,
        }
    }

    /// Replace the root node's layout style.
    pub fn with_root_style(mut self, style: LayoutStyle) -> Self {
        self.root.style = style;
        self
    }

    /// The root node identifier.
    pub fn root_id(&self) -> WidgetId {
        self.root.id
    }

    /// The root rectangle after the last layout pass.
    pub fn root_rect(&self) -> Rect {
        self.root.rect
    }

    /// Look up a node's rectangle after the last layout pass.
    pub fn rect(&self, id: WidgetId) -> Option<Rect> {
        find_node(&self.root, id).map(|node| node.rect)
    }

    /// Add a child to `parent`.
    ///
    /// Returns `None` if `parent` does not exist. The child uses `style` for
    /// layout; its final rectangle is assigned by [`Tree::layout`].
    pub fn add_child(
        &mut self,
        parent: WidgetId,
        widget: impl Widget + 'static,
        style: LayoutStyle,
    ) -> Option<WidgetId> {
        // 先确认 parent 存在, 避免无效调用消耗一个 id.
        find_node(&self.root, parent)?;

        let id = self.next_id();
        let node = Node::new(Box::new(widget), id, style);
        find_node_mut(&mut self.root, parent)
            .expect("parent was checked above")
            .children
            .push(node);
        Some(id)
    }

    /// Lay out the tree against the viewport.
    pub fn layout(&mut self, viewport: Viewport) -> Size {
        let mut taffy = TaffyTree::new();
        let mut ids = HashMap::new();
        let root = build_layout(&self.root, &mut taffy, &mut ids);

        let logical = viewport.logical_size();
        taffy
            .compute_layout(root, layout::available_space(logical.width, logical.height))
            .expect("taffy layout should succeed for a well-formed tree");

        apply_layout(&mut self.root, &taffy, &ids, Point::ZERO);
        self.root.rect.size()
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

    fn next_id(&mut self) -> WidgetId {
        let id = WidgetId::new(self.next_id);
        self.next_id += 1;
        id
    }
}

fn find_node(node: &Node, target: WidgetId) -> Option<&Node> {
    if node.id == target {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_node(child, target))
}

fn find_node_mut(node: &mut Node, target: WidgetId) -> Option<&mut Node> {
    if node.id == target {
        return Some(node);
    }
    node.children
        .iter_mut()
        .find_map(|child| find_node_mut(child, target))
}

fn build_layout(
    node: &Node,
    taffy: &mut TaffyTree<()>,
    ids: &mut HashMap<WidgetId, NodeId>,
) -> NodeId {
    let children: Vec<NodeId> = node
        .children
        .iter()
        .map(|child| build_layout(child, taffy, ids))
        .collect();

    let id = if children.is_empty() {
        taffy.new_leaf(node.style.to_taffy())
    } else {
        taffy.new_with_children(node.style.to_taffy(), &children)
    }
    .expect("taffy node creation should succeed");

    ids.insert(node.id, id);
    id
}

fn apply_layout(
    node: &mut Node,
    taffy: &TaffyTree<()>,
    ids: &HashMap<WidgetId, NodeId>,
    parent_origin: Point,
) {
    let id = ids[&node.id];
    let layout = taffy.layout(id).expect("taffy layout should exist");

    let origin = Point::new(
        parent_origin.x + layout.location.x as f64,
        parent_origin.y + layout.location.y as f64,
    );
    node.rect = Rect::from_origin_size(
        origin,
        Size::new(layout.size.width as f64, layout.size.height as f64),
    );

    for child in &mut node.children {
        apply_layout(child, taffy, ids, origin);
    }
}

fn paint_node(node: &mut Node, scene: &mut Scene) {
    {
        let mut cx = PaintCx::new(scene, node.rect);
        node.widget.paint(&mut cx);
    }

    for child in &mut node.children {
        paint_node(child, scene);
    }
}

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
    use crate::{Clear, Color, Dimension, FlexDirection, Notifier, NotifierBackend, PhysicalSize};

    struct NoopNotifier;

    impl NotifierBackend for NoopNotifier {
        fn request_redraw(&self) {}
    }

    fn viewport() -> Viewport {
        Viewport::new(PhysicalSize::new(200, 100), 1.0)
    }

    #[test]
    fn clear_fills_the_viewport() {
        let mut tree = Tree::new(Clear::new(Color::from_rgb8(10, 20, 30)));

        let size = tree.layout(viewport());

        assert_eq!(size, Size::new(200.0, 100.0));
        assert_eq!(
            tree.root_rect(),
            Rect::from_origin_size(Point::ZERO, Size::new(200.0, 100.0))
        );
    }

    #[test]
    fn clear_paints_one_filled_rectangle() {
        let mut tree = Tree::new(Clear::new(Color::from_rgb8(10, 20, 30)));
        tree.layout(viewport());

        let mut scene = Scene::new();
        tree.paint(&mut scene);

        assert_eq!(scene.ops().len(), 1);
    }

    #[test]
    fn events_reach_the_root_widget() {
        struct Handler;

        impl Widget for Handler {
            fn event(&mut self, _cx: &mut EventCx<'_>, _event: &Event) -> EventResponse {
                EventResponse::handled()
            }
        }

        let mut tree = Tree::new(Handler);
        let notifier = Notifier::new(NoopNotifier);

        let response = tree.event(viewport(), &notifier, &Event::CloseRequested);

        assert!(response.is_handled());
    }

    #[test]
    fn lays_out_a_fixed_size_child() {
        let mut tree = Tree::new(Clear::new(Color::from_rgb8(0, 0, 0)));
        let child = tree
            .add_child(
                tree.root_id(),
                Clear::new(Color::from_rgb8(1, 2, 3)),
                LayoutStyle::new()
                    .width(Dimension::length(50.0))
                    .height(Dimension::length(20.0)),
            )
            .expect("root exists");

        tree.layout(viewport());

        assert_eq!(
            tree.rect(child),
            Some(Rect::from_origin_size(Point::ZERO, Size::new(50.0, 20.0)))
        );
    }

    #[test]
    fn resolves_percentage_sizes() {
        let mut tree = Tree::new(Clear::new(Color::from_rgb8(0, 0, 0)));
        let child = tree
            .add_child(
                tree.root_id(),
                Clear::new(Color::from_rgb8(1, 2, 3)),
                LayoutStyle::new()
                    .width(Dimension::percent(0.5))
                    .height(Dimension::percent(0.25)),
            )
            .expect("root exists");

        tree.layout(viewport());

        assert_eq!(
            tree.rect(child),
            Some(Rect::from_origin_size(Point::ZERO, Size::new(100.0, 25.0)))
        );
    }

    #[test]
    fn lays_out_nested_children() {
        let mut tree = Tree::new(Clear::new(Color::from_rgb8(0, 0, 0)))
            .with_root_style(LayoutStyle::fill().flex_direction(FlexDirection::Column));

        let first = tree
            .add_child(
                tree.root_id(),
                Clear::new(Color::from_rgb8(1, 2, 3)),
                LayoutStyle::new().height(Dimension::length(50.0)),
            )
            .expect("root exists");

        let second = tree
            .add_child(
                tree.root_id(),
                Clear::new(Color::from_rgb8(4, 5, 6)),
                LayoutStyle::new()
                    .height(Dimension::length(50.0))
                    .flex_direction(FlexDirection::Row),
            )
            .expect("root exists");

        let nested = tree
            .add_child(
                second,
                Clear::new(Color::from_rgb8(7, 8, 9)),
                LayoutStyle::new()
                    .width(Dimension::percent(0.5))
                    .height(Dimension::percent(1.0)),
            )
            .expect("second exists");

        tree.layout(viewport());

        assert_eq!(
            tree.rect(first),
            Some(Rect::from_origin_size(Point::ZERO, Size::new(200.0, 50.0)))
        );
        assert_eq!(
            tree.rect(second),
            Some(Rect::from_origin_size(
                Point::new(0.0, 50.0),
                Size::new(200.0, 50.0)
            ))
        );
        assert_eq!(
            tree.rect(nested),
            Some(Rect::from_origin_size(
                Point::new(0.0, 50.0),
                Size::new(100.0, 50.0)
            ))
        );
    }

    #[test]
    fn rejects_unknown_parent() {
        let mut tree = Tree::new(Clear::new(Color::from_rgb8(0, 0, 0)));
        let child = tree.add_child(
            WidgetId::new(999),
            Clear::new(Color::from_rgb8(1, 2, 3)),
            LayoutStyle::default(),
        );

        assert!(child.is_none());
    }
}
