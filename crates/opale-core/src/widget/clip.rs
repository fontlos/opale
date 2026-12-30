//! Bounds-clipping container widget supporting sharp and rounded rectangles.

use std::any::Any;

use kurbo::{Point, Rect, RoundedRect, RoundedRectRadii, Size};
use opale_scene::ClipShape;

use crate::Widget;
use crate::layout::BoxConstraints;
use crate::widget::LayoutCx;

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
