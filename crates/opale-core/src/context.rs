//! Scoped contexts passed to widgets during layout, painting, and event routing.

use kurbo::{Point, Rect, Size};
use opale_platform::command::CursorIcon;
use opale_platform::event::PointerId;
use opale_platform::{HostCommand, Viewport, WindowId};
use opale_scene::Scene;

use crate::event::EventPhase;
use crate::layout::BoxConstraints;
use crate::tree::{DirtyFlags, NodeId, UiTree};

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

    /// Number of direct children attached to this node.
    pub fn child_count(&self) -> usize {
        self.tree.children(self.node_id).map_or(0, <[NodeId]>::len)
    }

    /// Return the direct child identifier at `index` in visual order without allocating.
    pub fn child_at(&self, index: usize) -> Option<NodeId> {
        self.tree.children(self.node_id)?.get(index).copied()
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

    /// The widget's local bounds (`(0, 0)` to `size`) in logical pixels.
    ///
    /// `UiTree::paint` applies the node's layout origin transform automatically
    /// so recorded [`SceneFragment`](opale_scene::SceneFragment) caches stay
    /// valid even when a subtree moves.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
}

#[derive(Default)]
pub(crate) struct EventOutcome {
    pub(crate) handled: bool,
    pub(crate) stop_propagation: bool,
    pub(crate) dirty: DirtyFlags,
    pub(crate) focus_request: Option<Option<NodeId>>,
    pub(crate) capture_requests: Vec<(PointerId, Option<NodeId>)>,
    pub(crate) cursor_override: Option<CursorIcon>,
}

/// Context available while a widget handles a routed [`UiEvent`](crate::UiEvent).
pub struct EventCx<'a> {
    window_id: WindowId,
    viewport: &'a Viewport,
    node_id: NodeId,
    target: NodeId,
    phase: EventPhase,
    bounds: Rect,
    is_focused: bool,
    is_hovered: bool,
    commands: &'a mut Vec<HostCommand>,
    outcome: EventOutcome,
}

impl<'a> EventCx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        window_id: WindowId,
        viewport: &'a Viewport,
        node_id: NodeId,
        target: NodeId,
        phase: EventPhase,
        bounds: Rect,
        is_focused: bool,
        is_hovered: bool,
        commands: &'a mut Vec<HostCommand>,
    ) -> Self {
        Self {
            window_id,
            viewport,
            node_id,
            target,
            phase,
            bounds,
            is_focused,
            is_hovered,
            commands,
            outcome: EventOutcome::default(),
        }
    }

    pub(crate) fn into_outcome(self) -> EventOutcome {
        self.outcome
    }

    /// The window receiving this event.
    pub const fn window_id(&self) -> WindowId {
        self.window_id
    }

    /// The current window viewport.
    pub fn viewport(&self) -> &Viewport {
        self.viewport
    }

    /// The node currently executing `Widget::event`.
    pub const fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The deepest hit-tested or focused target node for this event.
    pub const fn target(&self) -> NodeId {
        self.target
    }

    /// The current propagation phase (`Capture`, `Target`, or `Bubble`).
    pub const fn phase(&self) -> EventPhase {
        self.phase
    }

    /// This node's rectangle in logical window coordinates.
    pub const fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Convert a window-space point into this node's local coordinate space.
    pub fn to_local(&self, window_point: Point) -> Point {
        Point::new(
            window_point.x - self.bounds.x0,
            window_point.y - self.bounds.y0,
        )
    }

    /// Whether this node currently holds keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.is_focused
    }

    /// Whether this node is currently on the primary pointer's hover path.
    pub const fn is_hovered(&self) -> bool {
        self.is_hovered
    }

    /// Mark the event as handled without stopping further propagation.
    pub fn mark_handled(&mut self) {
        self.outcome.handled = true;
    }

    /// Mark the event as handled and stop further capture/target/bubble propagation.
    pub fn stop_propagation(&mut self) {
        self.outcome.handled = true;
        self.outcome.stop_propagation = true;
    }

    /// Mark this node dirty; layout or paint dirtiness also queues a window redraw.
    pub fn mark_dirty(&mut self, flags: DirtyFlags) {
        self.outcome.dirty.insert(flags);
        if flags.intersects(DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::TRANSFORM) {
            self.commands
                .push(HostCommand::RequestRedraw(self.window_id));
        }
    }

    /// Request keyboard focus for this node.
    pub fn request_focus(&mut self) {
        self.outcome.focus_request = Some(Some(self.node_id));
    }

    /// Clear keyboard focus if held by this node.
    pub fn release_focus(&mut self) {
        self.outcome.focus_request = Some(None);
    }

    /// Capture subsequent events from `pointer` until release or pointer-up.
    pub fn capture_pointer(&mut self, pointer: PointerId) {
        self.outcome
            .capture_requests
            .push((pointer, Some(self.node_id)));
    }

    /// Release an active capture for `pointer`.
    pub fn release_pointer_capture(&mut self, pointer: PointerId) {
        self.outcome.capture_requests.push((pointer, None));
    }

    /// Ask the host to update the window's mouse cursor icon explicitly (for example during a drag).
    pub fn set_cursor(&mut self, cursor: CursorIcon) {
        self.outcome.cursor_override = Some(cursor);
    }

    /// Emit an arbitrary [`HostCommand`] for the platform host to execute.
    pub fn push_command(&mut self, command: HostCommand) {
        self.commands.push(command);
    }
}
