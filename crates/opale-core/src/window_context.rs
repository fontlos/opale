//! Per-window event-loop context.

use crate::{Notifier, Viewport, WindowId};

/// State shared with the engine while handling a window's events.
///
/// The runner creates this after the native window exists and updates the
/// viewport when the window is resized or the scale factor changes.
#[derive(Clone, Debug)]
pub struct WindowContext {
    window_id: WindowId,
    viewport: Viewport,
    notifier: Notifier,
}

impl WindowContext {
    /// Create a context.
    pub fn new(window_id: WindowId, viewport: Viewport, notifier: Notifier) -> Self {
        Self {
            window_id,
            viewport,
            notifier,
        }
    }

    /// The window identifier.
    pub fn window_id(&self) -> WindowId {
        self.window_id
    }

    /// The current viewport.
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    // TODO(T7, 0.6): 现在为了跨 crate 更新而公开; 之后收窄为 runner-only API.
    /// Update the viewport.
    ///
    /// This is intended for runner implementations; engine code should treat
    /// the value as read-only.
    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.viewport = viewport;
    }

    /// The notifier for this window.
    pub fn notifier(&self) -> &Notifier {
        &self.notifier
    }

    /// Ask the event loop to request a redraw.
    pub fn request_redraw(&self) {
        self.notifier.request_redraw();
    }
}
