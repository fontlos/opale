//! The Opale core.
//!
//! This crate owns the retained widget tree, event routing, layout driving,
//! invalidation and frame scheduling.

// 作为核心, 只依赖于契约 crate (`opale-signal`, `opale-scene`, `opale-text`, `opale-platform`)
// 不依赖 runner, renderer 或平台实现.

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
