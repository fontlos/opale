//! Opale, a reactive GUI framework.

// 门面是唯一知道具体后端并做 feature 组合的地方.

mod app;

pub use app::App;
pub use opale_core::{
    Align, Alignment, Axis, BoxConstraints, Clear, Color, CrossAxisAlignment, DirtyFlags,
    EdgeInsets, Event, EventResponse, Expanded, Flex, MainAxisAlignment, NodeId, Notifier, Padding,
    PhysicalSize, Point, Rect, Rectangle, Size, SizedBox, Stack, UiTree, Viewport, Widget,
    WindowConfig, WindowId,
};

/// Common imports for applications.
pub mod prelude {
    pub use crate::{
        Align, Alignment, App, Axis, BoxConstraints, Clear, Color, CrossAxisAlignment, EdgeInsets,
        Event, EventResponse, Expanded, Flex, MainAxisAlignment, NodeId, Padding, Rectangle, Size,
        SizedBox, Stack, UiTree, Viewport, Widget, WindowConfig,
    };
}
