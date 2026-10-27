//! The Opale headless UI engine.
//!
//! This crate owns the generational-arena retained [`UiTree`], native
//! [`BoxConstraints`] incremental layout, Z-order hit-testing, focus/capture
//! management, and three-phase event dispatch, without depending on any
//! reactive runtime, host, or renderer.

mod arena;
mod constraints;
mod context;
mod dirty;
mod event;
mod tree;
mod widget;
mod widgets;

pub use arena::NodeId;
pub use constraints::{BoxConstraints, EdgeInsets};
pub use context::{EventCx, LayoutCx, PaintCx};
pub use dirty::DirtyFlags;
pub use event::{EventPhase, UiEvent};
pub use kurbo::{Point, Rect, Size};
pub use opale_platform::{
    CursorIcon, ElementState, HostCommand, ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey,
    PhysicalKey, PhysicalSize, PlatformEvent, PointerButton, PointerId, PointerType, ScrollDelta,
    Viewport, WindowDescriptor, WindowId,
};
pub use opale_scene::{Color, Scene};
pub use tree::UiTree;
pub use widget::Widget;
pub use widgets::{
    Align, Alignment, Axis, Clear, Clip, CrossAxisAlignment, Expanded, Flex, MainAxisAlignment,
    Padding, Rectangle, SizedBox, Stack,
};
