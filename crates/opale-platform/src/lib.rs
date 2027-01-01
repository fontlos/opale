//! Platform-agnostic window, event, command, wake, and service contracts for Opale.
//!
//! This leaf crate sits at the bottom of the dependency graph: both the
//! headless engine (`opale-core`) and platform hosts (such as
//! `opale-host-winit`) depend downward on `opale-platform`.
//!
//! Detailed contracts live in domain submodules ([`command`], [`event`],
//! [`service`], [`wake`], and [`window`]), while the crate root re-exports the
//! core top-level contract types.

pub mod command;
pub mod event;
pub mod host;
pub mod service;
pub mod wake;
pub mod window;

pub use command::HostCommand;
pub use event::PlatformEvent;
pub use host::{Host, HostHandler, INITIAL_WINDOW_ID, NoopHost};
pub use kurbo::{Point, Rect, Size};
pub use service::PlatformServices;
pub use wake::WakeHandle;
pub use window::{
    HeadlessWindow, NativeWindow, PhysicalSize, Viewport, WindowDescriptor, WindowId,
};
