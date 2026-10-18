//! Platform-agnostic window, command, and wake contracts for Opale.
//!
//! This leaf crate sits at the bottom of the dependency graph: both the
//! headless engine (`opale-core`) and platform hosts (such as
//! `opale-host-winit`) depend downward on `opale-platform`.

mod command;
mod wake;
mod window;

pub use command::{CursorIcon, HostCommand, TimerId};
pub use kurbo::{Point, Rect, Size};
pub use wake::{WakeBackend, WakeHandle};
pub use window::{NativeWindow, PhysicalSize, Viewport, WindowDescriptor, WindowId};
