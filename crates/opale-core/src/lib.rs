//! The Opale headless UI engine.
//!
//! This crate owns the generational-arena retained [`UiTree`], native
//! [`BoxConstraints`] incremental layout, built-in layout primitives, and event
//! dispatch, without depending on any reactive runtime, host, or renderer.

mod arena;
mod constraints;
mod context;
mod dirty;
mod event;
mod notifier;
mod tree;
mod viewport;
mod widget;
mod widgets;
mod window;
mod window_context;
mod window_id;

pub use arena::NodeId;
pub use constraints::{BoxConstraints, EdgeInsets};
pub use context::{EventCx, LayoutCx, PaintCx};
pub use dirty::DirtyFlags;
pub use event::{
    ElementState, Event, EventResponse, Key, Modifiers, NamedKey, PointerButton, WheelDelta,
};
pub use kurbo::{Point, Rect, Size};
pub use notifier::{Notifier, NotifierBackend};
pub use opale_scene::{Color, Scene};
pub use tree::UiTree;
pub use viewport::{PhysicalSize, Viewport};
pub use widget::Widget;
pub use widgets::{
    Align, Alignment, Axis, Clear, CrossAxisAlignment, Expanded, Flex, MainAxisAlignment, Padding,
    Rectangle, SizedBox, Stack,
};
pub use window::WindowConfig;
pub use window_context::WindowContext;
pub use window_id::WindowId;
