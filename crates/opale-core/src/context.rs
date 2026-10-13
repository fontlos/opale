//! Contexts passed to widgets during layout, painting and event handling.

// Widgets 接收到的来自引擎的短期借用, 不应该储存上下文, 只保留它们拥有的数据.

use kurbo::Rect;
use opale_scene::Scene;

use crate::{Notifier, Viewport};

/// Context available while a widget computes its layout.
pub struct LayoutCx<'a> {
    viewport: &'a Viewport,
}

impl<'a> LayoutCx<'a> {
    // 0.7 由 taffy 驱动布局; measure 回调在文本接入时才会用到, 先保留构造器.
    #[allow(dead_code)]
    pub(crate) fn new(viewport: &'a Viewport) -> Self {
        Self { viewport }
    }

    /// The window viewport for this layout pass.
    pub fn viewport(&self) -> &Viewport {
        self.viewport
    }
}

/// Context available while a widget paints into the scene.
pub struct PaintCx<'a> {
    scene: &'a mut Scene,
    bounds: Rect,
}

impl<'a> PaintCx<'a> {
    pub(crate) fn new(scene: &'a mut Scene, bounds: Rect) -> Self {
        Self { scene, bounds }
    }

    /// The scene being built for the current frame.
    pub fn scene(&mut self) -> &mut Scene {
        self.scene
    }

    /// The widget's layout rectangle in logical pixels.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
}

/// Context available while a widget handles an event.
pub struct EventCx<'a> {
    viewport: &'a Viewport,
    notifier: &'a Notifier,
}

impl<'a> EventCx<'a> {
    pub(crate) fn new(viewport: &'a Viewport, notifier: &'a Notifier) -> Self {
        Self { viewport, notifier }
    }

    /// The current window viewport.
    pub fn viewport(&self) -> &Viewport {
        self.viewport
    }

    /// The notifier for requesting a redraw from this window.
    pub fn notifier(&self) -> &Notifier {
        self.notifier
    }
}
