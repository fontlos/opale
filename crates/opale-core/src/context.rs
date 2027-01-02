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

    /// Mark the widget currently being laid out dirty for [`DirtyFlags::PAINT`].
    ///
    /// Useful for containers whose own visual chrome or overlay (such as scrollbars)
    /// depends on child layout measurements even when the container's outer size is unchanged.
    pub fn mark_paint_dirty(&mut self) {
        self.tree.mark_dirty(self.node_id, DirtyFlags::PAINT);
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

    /// Lay out all direct children with `bc` unchanged at `Point::ZERO` and return the constrained bounding size.
    ///
    /// Used by layout-transparent single-child wrappers (`Opacity`, `Visibility`, `Disabled`, `Clip`, `Expanded`, `Show`/`Match`).
    pub fn layout_passthrough(&mut self, bc: BoxConstraints) -> Size {
        let mut max_size = Size::ZERO;
        for idx in 0..self.child_count() {
            if let Some(child) = self.child_at(idx) {
                let size = self.layout_child(child, bc);
                self.place_child(child, Point::ZERO);
                max_size.width = max_size.width.max(size.width);
                max_size.height = max_size.height.max(size.height);
            }
        }
        bc.constrain(max_size)
    }
}

/// Context available while a widget records drawing operations into a [`Scene`].
pub struct PaintCx<'a> {
    scene: &'a mut Scene,
    bounds: Rect,
    disabled: bool,
}

impl<'a> PaintCx<'a> {
    pub(crate) fn new(scene: &'a mut Scene, bounds: Rect, disabled: bool) -> Self {
        Self {
            scene,
            bounds,
            disabled,
        }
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

    /// Whether this node or any ancestor is currently disabled.
    ///
    /// Propagated top-down during `UiTree::paint` so themed controls can render
    /// disabled visuals without per-widget reactive subscriptions.
    pub const fn is_disabled(&self) -> bool {
        self.disabled
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FocusRequest {
    Acquire(NodeId),
    ReleaseIfOwned(NodeId),
}

pub(crate) struct EventDeliveryMeta {
    pub(crate) window_id: WindowId,
    pub(crate) node_id: NodeId,
    pub(crate) target: NodeId,
    pub(crate) phase: EventPhase,
    pub(crate) bounds: Rect,
    pub(crate) is_focused: bool,
    pub(crate) is_hovered: bool,
}

#[derive(Default)]
pub(crate) struct EventOutcome {
    pub(crate) handled: bool,
    pub(crate) stop_propagation: bool,
    pub(crate) dirty: DirtyFlags,
    pub(crate) focus_request: Option<FocusRequest>,
    pub(crate) capture_requests: Vec<(PointerId, Option<NodeId>)>,
    pub(crate) cursor_override: Option<CursorIcon>,
}

/// Context available while a widget handles a routed [`UiEvent`](crate::UiEvent).
pub struct EventCx<'a> {
    viewport: &'a Viewport,
    meta: EventDeliveryMeta,
    commands: &'a mut Vec<HostCommand>,
    outcome: EventOutcome,
}

impl<'a> EventCx<'a> {
    pub(crate) fn new(
        viewport: &'a Viewport,
        meta: EventDeliveryMeta,
        commands: &'a mut Vec<HostCommand>,
    ) -> Self {
        Self {
            viewport,
            meta,
            commands,
            outcome: EventOutcome::default(),
        }
    }

    pub(crate) fn into_outcome(self) -> EventOutcome {
        self.outcome
    }

    /// The window receiving this event.
    pub const fn window_id(&self) -> WindowId {
        self.meta.window_id
    }

    /// The current window viewport.
    pub fn viewport(&self) -> &Viewport {
        self.viewport
    }

    /// The node currently executing `Widget::event`.
    pub const fn node_id(&self) -> NodeId {
        self.meta.node_id
    }

    /// The deepest hit-tested or focused target node for this event.
    pub const fn target(&self) -> NodeId {
        self.meta.target
    }

    /// The current propagation phase (`Capture`, `Target`, or `Bubble`).
    pub const fn phase(&self) -> EventPhase {
        self.meta.phase
    }

    /// This node's rectangle in logical window coordinates.
    pub const fn bounds(&self) -> Rect {
        self.meta.bounds
    }

    /// Convert a window-space point into this node's local coordinate space.
    pub fn to_local(&self, window_point: Point) -> Point {
        Point::new(
            window_point.x - self.meta.bounds.x0,
            window_point.y - self.meta.bounds.y0,
        )
    }

    /// Whether this node currently holds keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.meta.is_focused
    }

    /// Whether this node is currently on the primary pointer's hover path.
    pub const fn is_hovered(&self) -> bool {
        self.meta.is_hovered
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

    /// Mark this node dirty; layout, paint, or transform dirtiness also queues a window redraw.
    pub fn mark_dirty(&mut self, flags: DirtyFlags) {
        self.outcome.dirty.insert(flags);
        if flags.needs_redraw() {
            self.commands
                .push(HostCommand::RequestRedraw(self.meta.window_id));
        }
    }

    /// Request keyboard focus for this node.
    pub fn request_focus(&mut self) {
        self.outcome.focus_request = Some(FocusRequest::Acquire(self.meta.node_id));
    }

    /// Clear keyboard focus if held by this node.
    pub fn release_focus(&mut self) {
        self.outcome.focus_request = Some(FocusRequest::ReleaseIfOwned(self.meta.node_id));
    }

    /// Capture subsequent events from `pointer` until release or pointer-up.
    pub fn capture_pointer(&mut self, pointer: PointerId) {
        self.outcome
            .capture_requests
            .push((pointer, Some(self.meta.node_id)));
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
