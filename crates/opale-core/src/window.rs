//! Window configuration.

// TODO(T9): 当前只支持单窗口; 多窗口/根组件时收口成 `LaunchConfig` + `WindowConfig`.

use kurbo::Size;

// 尺寸是逻辑像素; runner 按显示器缩放换算成物理像素.
/// Configuration for a window.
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

    // 只记录请求值, 小于 1 将会被 runner 限制为 1
    /// Set the window size in logical pixels.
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

// 窗口默认可调整大小, 标题为 `Opale`.
impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Opale".to_owned(),
            size: Size::new(800.0, 600.0),
            resizable: true,
        }
    }
}
