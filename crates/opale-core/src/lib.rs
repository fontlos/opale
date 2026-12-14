//! The Opale headless UI engine.
//!
//! This crate owns the generational-arena retained [`UiTree`], native
//! [`BoxConstraints`] incremental layout, Z-order hit-testing, focus/capture
//! management, three-phase event dispatch, deferred [`PatchQueue`], cached
//! [`SceneFragment`] painting, accessibility
//! [`Semantics`], and the multi-window headless [`Engine`].

mod arena;
mod constraints;
mod context;
mod dirty;
mod engine;
mod event;
mod patch;
mod semantics;
mod tree;
mod widget;
mod widgets;

pub use arena::NodeId;
pub use constraints::{BoxConstraints, EdgeInsets};
pub use context::{EventCx, LayoutCx, PaintCx};
pub use dirty::DirtyFlags;
pub use engine::Engine;
pub use event::{EventPhase, UiEvent};
pub use kurbo::{Point, Rect, Size};
pub use opale_platform::command::CursorIcon;
pub use opale_platform::event::{
    ElementState, ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey, PhysicalKey, PointerButton,
    PointerId, PointerType, ScrollDelta,
};
pub use opale_platform::window::PhysicalSize;
pub use opale_platform::{HostCommand, PlatformEvent, Viewport, WindowDescriptor, WindowId};
pub use opale_scene::{Color, Scene, SceneFragment};
pub use patch::{PatchQueue, TreeMutator, TreePatch, WidgetUpdater};
pub use semantics::{Role, Semantics};
pub use tree::UiTree;
pub use widget::Widget;
pub use widgets::{
    Align, AlignItems, Alignment, Axis, Clip, Expanded, Flex, Justify, Opacity, Padding, Rectangle,
    SizedBox, Stack, Visibility,
};
