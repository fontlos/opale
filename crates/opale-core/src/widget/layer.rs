//! Visual, clipping, and interaction layer wrappers ([`Clip`], [`Opacity`],
//! [`Visibility`], and [`Disabled`]) that preserve child layout constraints.

use std::any::Any;

use kurbo::{Point, Rect, RoundedRect, RoundedRectRadii, Size};
use opale_scene::ClipShape;

use crate::layout::BoxConstraints;
use crate::widget::{LayoutCx, Widget};

/// A layout-transparent container that clips both painting and pointer hit-testing
/// to its laid-out bounds (sharp rectangle or rounded rectangle).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clip {
    radii: RoundedRectRadii,
}

impl Clip {
    /// Create a sharp-cornered bounds-clipping container.
    pub const fn new() -> Self {
        Self {
            radii: RoundedRectRadii::from_single_radius(0.0),
        }
    }

    /// Create a rounded-rectangle clipping container with uniform corner `radius`.
    pub fn rounded(radius: f64) -> Self {
        Self {
            radii: RoundedRectRadii::from_single_radius(sanitize_radius(radius)),
        }
    }

    /// Create a rounded-rectangle clipping container with independent corner radii.
    pub fn rounded_radii(radii: RoundedRectRadii) -> Self {
        Self {
            radii: sanitize_radii(radii),
        }
    }

    /// Update the clipping corner radius uniformly.
    pub fn set_radius(&mut self, radius: f64) {
        self.radii = RoundedRectRadii::from_single_radius(sanitize_radius(radius));
    }

    /// Update the four independent corner radii.
    pub fn set_radii(&mut self, radii: RoundedRectRadii) {
        self.radii = sanitize_radii(radii);
    }

    /// Read the active corner radii.
    pub const fn radii(&self) -> RoundedRectRadii {
        self.radii
    }

    fn is_sharp(&self) -> bool {
        self.radii.top_left == 0.0
            && self.radii.top_right == 0.0
            && self.radii.bottom_right == 0.0
            && self.radii.bottom_left == 0.0
    }
}

impl Widget for Clip {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        cx.layout_passthrough(bc)
    }

    fn clip_shape(&self, bounds: Rect) -> Option<ClipShape> {
        if self.is_sharp() {
            Some(ClipShape::Rect(bounds))
        } else {
            Some(ClipShape::RoundedRect(RoundedRect::from_rect(
                bounds, self.radii,
            )))
        }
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
        cx.layout_passthrough(bc)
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
    pub const fn value(&self) -> bool {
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
        cx.layout_passthrough(bc)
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
        cx.layout_passthrough(bc)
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

fn sanitize_radius(radius: f64) -> f64 {
    if radius.is_finite() {
        radius.max(0.0)
    } else {
        0.0
    }
}

fn sanitize_radii(radii: RoundedRectRadii) -> RoundedRectRadii {
    RoundedRectRadii::new(
        sanitize_radius(radii.top_left),
        sanitize_radius(radii.top_right),
        sanitize_radius(radii.bottom_right),
        sanitize_radius(radii.bottom_left),
    )
}

fn sanitize_opacity(opacity: f32) -> f32 {
    if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        1.0
    }
}
