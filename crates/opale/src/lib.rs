//! Opale, a reactive GUI framework.

// 门面是唯一知道具体后端并做 feature 组合的地方.

mod app;

pub use app::App;
pub use opale_core::{
    Align, Alignment, Axis, BoxConstraints, Clear, Clip, Color, CrossAxisAlignment, CursorIcon,
    DirtyFlags, EdgeInsets, ElementState, EventPhase, Expanded, Flex, HostCommand, ImeEvent,
    KeyEvent, LogicalKey, MainAxisAlignment, Modifiers, NamedKey, NodeId, Padding, PhysicalKey,
    PhysicalSize, PlatformEvent, Point, PointerButton, PointerId, PointerType, Rect, Rectangle,
    ScrollDelta, Size, SizedBox, Stack, UiEvent, UiTree, Viewport, Widget, WindowDescriptor,
    WindowId,
};

/// Common imports for applications.
pub mod prelude {
    pub use crate::{
        Align, Alignment, App, Axis, BoxConstraints, Clear, Clip, Color, CrossAxisAlignment,
        CursorIcon, EdgeInsets, EventPhase, Expanded, Flex, MainAxisAlignment, NodeId, Padding,
        Rectangle, Size, SizedBox, Stack, UiEvent, UiTree, Viewport, Widget, WindowDescriptor,
    };
}
