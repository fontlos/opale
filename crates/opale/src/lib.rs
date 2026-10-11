//! Opale, a reactive GUI framework.

// 门面是唯一知道具体后端并做 feature 组合的地方.
// TODO(T4, 0.6): App 目前硬编码 winit runner 与 CPU feature; 多 runner 时抽 trait.
// 0.4 只提供"开窗 + CPU 清屏"; 0.5 把 core 的事件词汇接到 runner; 0.6 再接组件树.

#[cfg(feature = "render-vello-cpu")]
mod clear;

pub use opale_core::{
    Event, EventResponse, Notifier, PhysicalSize, Size, Viewport, WindowConfig, WindowId,
};
#[cfg(feature = "render-vello-cpu")]
pub use opale_scene::Color;

/// The application entry point.
pub struct App {
    window: WindowConfig,
    #[cfg(feature = "render-vello-cpu")]
    clear: Color,
}

impl App {
    /// Create a new application with a default window.
    pub fn new() -> Self {
        Self {
            window: WindowConfig::default(),
            #[cfg(feature = "render-vello-cpu")]
            clear: Color::from_rgb8(30, 30, 46),
        }
    }

    /// Replace the window configuration.
    pub fn with_window(mut self, window: WindowConfig) -> Self {
        self.window = window;
        self
    }

    /// Set the color used to clear the window before drawing.
    #[cfg(feature = "render-vello-cpu")]
    pub fn with_clear(mut self, color: Color) -> Self {
        self.clear = color;
        self
    }

    /// Open the configured window and run until it is closed.
    pub fn run(self) -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(feature = "render-vello-cpu")]
        {
            opale_runner_winit::run_with(self.window, clear::ClearHandler::new(self.clear))
        }
        #[cfg(not(feature = "render-vello-cpu"))]
        {
            opale_runner_winit::run(self.window)
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}
