//! Window configuration owned by the engine.

use kurbo::Size;

/// Configuration for a window.
///
/// Sizes are in logical pixels,
/// the runner converts them to physical pixels using the monitor scale factor.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowConfig {
    title: String,
    size: Size,
    resizable: bool,
}

impl WindowConfig {
    /// Create a default window configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the window title.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Set the window size in logical pixels.
    ///
    /// Values below one logical pixel are clamped by the runner.
    pub fn with_size(mut self, width: f64, height: f64) -> Self {
        self.size = Size::new(width, height);
        self
    }

    /// Set whether the window can be resized.
    pub fn with_resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// The window title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The requested window size in logical pixels.
    pub fn size(&self) -> Size {
        self.size
    }

    /// Whether the window can be resized.
    pub fn resizable(&self) -> bool {
        self.resizable
    }
}

// 窗口默认可调整大小, 标题为 `Opale`
impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Opale".to_owned(),
            size: Size::new(800.0, 600.0),
            resizable: true,
        }
    }
}
