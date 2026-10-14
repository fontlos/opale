//! Opale, a reactive GUI framework.

// 门面是唯一知道具体后端并做 feature 组合的地方.
// 0.6 起 App 持有树、窗口和渲染器; 0.9 再接 Signal.

mod app;

pub use app::App;
pub use opale_core::{
    Clear, Color, Dimension, Event, EventResponse, FlexDirection, LayoutStyle, Notifier,
    PhysicalSize, Point, Rect, Rectangle, Size, Tree, Viewport, Widget, WidgetId, WindowConfig,
    WindowId,
};

/// Common imports for applications.
pub mod prelude {
    pub use crate::{
        App, Clear, Color, Dimension, Event, EventResponse, FlexDirection, LayoutStyle, Rectangle,
        Size, Tree, Viewport, Widget, WindowConfig,
    };
}
