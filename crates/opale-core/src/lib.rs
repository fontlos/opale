//! The Opale core.
//!
//! This crate owns the retained widget tree, event routing, layout driving,
//! invalidation and frame scheduling.

// 作为核心, 只依赖于契约 crate (`opale-signal`, `opale-scene`, `opale-text`, `opale-platform`)
// 不依赖 runner, renderer 或平台实现.

mod constraints;
mod event;
mod notifier;
mod viewport;
mod window;
mod window_context;
mod window_id;

pub use constraints::Constraints;
pub use event::{
    ElementState, Event, EventResponse, Key, Modifiers, NamedKey, PointerButton, WheelDelta,
};
pub use kurbo::{Point, Size};
pub use notifier::{Notifier, NotifierBackend};
pub use viewport::{PhysicalSize, Viewport};
pub use window::WindowConfig;
pub use window_context::WindowContext;
pub use window_id::WindowId;
