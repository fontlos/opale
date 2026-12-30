//! Visual and interaction layer wrappers ([`Opacity`], [`Visibility`], and [`Disabled`])
//! that preserve child layout constraints.

use std::any::Any;

use kurbo::{Point, Rect, Size};

use crate::layout::BoxConstraints;
use crate::widget::{LayoutCx, Widget};

/// A layout-transparent wrapper that applies group opacity (`0.0..=1.0`) to its subtree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opacity {
    opacity: f32,
}

impl Opacity {
    /// Create an opacity wrapper clamped to `0.0..=1.0` (non-finite values default to `1.0`).
    pub fn new(opacity: f32) -> Self {
        Self {
            opacity: sanitize_opacity(opacity),
        }
    }

    /// Read the clamped opacity value.
    pub const fn value(&self) -> f32 {
        self.opacity
    }

    /// Update the clamped opacity value.
    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = sanitize_opacity(opacity);
    }
}

impl Default for Opacity {
    fn default() -> Self {
        Self { opacity: 1.0 }
    }
}

impl Widget for Opacity {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        passthrough_layout(cx, bc)
    }

    fn opacity(&self) -> f32 {
        self.opacity
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn forwards_flex(&self) -> bool {
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// A layout-transparent wrapper that hides painting, hit-testing, and focus while keeping layout space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visibility {
    visible: bool,
}

impl Visibility {
    /// Create a visibility wrapper (`true` renders normally, `false` preserves layout space only).
    pub const fn new(visible: bool) -> Self {
        Self { visible }
    }

    /// Whether the wrapped subtree is currently visible.
    pub const fn is_shown(&self) -> bool {
        self.visible
    }

    /// Update the visibility flag.
    pub const fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }
}

impl Default for Visibility {
    fn default() -> Self {
        Self { visible: true }
    }
}

impl Widget for Visibility {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        passthrough_layout(cx, bc)
    }

    fn is_visible(&self) -> bool {
        self.visible
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn forwards_flex(&self) -> bool {
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// A layout-transparent wrapper that disables hit-testing, focus, and input events
/// for its entire subtree while preserving layout and painting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Disabled {
    disabled: bool,
}

impl Disabled {
    /// Create a disabled-state wrapper (`true` blocks interaction across the subtree).
    pub const fn new(disabled: bool) -> Self {
        Self { disabled }
    }

    /// Whether the wrapped subtree is currently disabled.
    pub const fn value(&self) -> bool {
        self.disabled
    }

    /// Update the disabled flag.
    pub const fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }
}

impl Widget for Disabled {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        passthrough_layout(cx, bc)
    }

    fn is_disabled(&self) -> bool {
        self.disabled
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn forwards_flex(&self) -> bool {
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

fn sanitize_opacity(opacity: f32) -> f32 {
    if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

// 透明包装节点原样透传 BoxConstraints, 确保 .opacity() / .visible() / .disabled() 不改变父子布局语义.
fn passthrough_layout(cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
    let mut max_size = Size::ZERO;
    for idx in 0..cx.child_count() {
        if let Some(child) = cx.child_at(idx) {
            let size = cx.layout_child(child, bc);
            cx.place_child(child, Point::ZERO);
            max_size.width = max_size.width.max(size.width);
            max_size.height = max_size.height.max(size.height);
        }
    }
    bc.constrain(max_size)
}
