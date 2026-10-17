//! The Opale core.
//!
//! This crate owns the retained widget tree, event routing, layout driving,
//! invalidation and frame scheduling.

// 作为纯无头引擎, 只向下依赖叶子契约 crate (`opale-platform`, `opale-scene`),
// 不依赖 host, renderer, reactive 实现或具体平台库.

mod clear;
mod constraints;
mod context;
mod event;
mod layout;
mod notifier;
mod rectangle;
mod tree;
mod viewport;
mod widget;
mod window;
mod window_context;
mod window_id;

pub use clear::Clear;
pub use constraints::Constraints;
pub use context::{EventCx, LayoutCx, PaintCx};
pub use event::{
    ElementState, Event, EventResponse, Key, Modifiers, NamedKey, PointerButton, WheelDelta,
};
pub use kurbo::{Point, Rect, Size};
pub use layout::{Dimension, FlexDirection, LayoutStyle};
pub use notifier::{Notifier, NotifierBackend};
pub use opale_scene::{Color, Scene};
pub use rectangle::Rectangle;
pub use tree::{Tree, WidgetId};
pub use viewport::{PhysicalSize, Viewport};
pub use widget::Widget;
pub use window::WindowConfig;
pub use window_context::WindowContext;
pub use window_id::WindowId;
