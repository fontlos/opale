//! Platform-agnostic window, event, command, wake, and service contracts for Opale.
//!
//! This leaf crate sits at the bottom of the dependency graph: both the
//! headless engine (`opale-core`) and platform hosts (such as
//! `opale-host-winit`) depend downward on `opale-platform`.

mod command;
mod event;
mod service;
mod wake;
mod window;

pub use command::{CursorIcon, HostCommand, TimerId};
pub use event::{
    Appearance, ElementState, ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey, PhysicalKey,
    PlatformEvent, PointerButton, PointerId, PointerType, ScrollDelta, SystemTheme,
};
pub use kurbo::{Point, Rect, Size};
pub use service::{
    ClipboardService, FileDialogOptions, FileDialogService, FileFilter, NoopPlatformServices,
    PlatformServices, ServiceCallback, ServiceError, TrayMenuItem, TrayService, UrlService,
};
pub use wake::{WakeBackend, WakeHandle};
pub use window::{NativeWindow, PhysicalSize, Viewport, WindowDescriptor, WindowId};
