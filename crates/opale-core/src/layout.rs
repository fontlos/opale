//! Native box constraints, edge insets, and alignment/axis layout types.

use kurbo::Size;

pub use crate::widget::align::Alignment;
pub use crate::widget::flex::{AlignItems, Axis, Justify};

/// Logical-pixel padding or margin insets on all four edges.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeInsets {
    /// Top inset in logical pixels.
    pub top: f64,
    /// Right inset in logical pixels.
    pub right: f64,
    /// Bottom inset in logical pixels.
    pub bottom: f64,
    /// Left inset in logical pixels.
    pub left: f64,
}

impl EdgeInsets {
    /// Zero insets on all sides.
    pub const ZERO: Self = Self {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    /// Uniform inset on all four sides.
    pub fn all(value: f64) -> Self {
        let v = sanitize_non_negative(value);
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    /// Symmetric horizontal (`left`/`right`) and vertical (`top`/`bottom`) insets.
    pub fn symmetric(horizontal: f64, vertical: f64) -> Self {
        let h = sanitize_non_negative(horizontal);
        let v = sanitize_non_negative(vertical);
        Self {
            top: v,
            right: h,
            bottom: v,
            left: h,
        }
    }

    /// Explicit insets for left, top, right, and bottom edges.
    pub fn ltrb(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self {
            top: sanitize_non_negative(top),
            right: sanitize_non_negative(right),
            bottom: sanitize_non_negative(bottom),
            left: sanitize_non_negative(left),
        }
    }

    /// Total horizontal inset (`left + right`).
    pub fn horizontal(self) -> f64 {
        self.left + self.right
    }

    /// Total vertical inset (`top + bottom`).
    pub fn vertical(self) -> f64 {
        self.top + self.bottom
    }

    /// Combined `(horizontal, vertical)` inset size.
    pub fn size(self) -> Size {
        Size::new(self.horizontal(), self.vertical())
    }
}

impl From<f64> for EdgeInsets {
    fn from(value: f64) -> Self {
        Self::all(value)
    }
}

impl From<(f64, f64)> for EdgeInsets {
    /// Convert `(horizontal, vertical)` insets into [`EdgeInsets`].
    fn from((horizontal, vertical): (f64, f64)) -> Self {
        Self::symmetric(horizontal, vertical)
    }
}

/// Minimum and maximum logical-pixel size bounds passed down during layout.
///
/// Follows the native box-constraints protocol: parents pass `BoxConstraints`
/// downward, children return their chosen [`Size`] upward, and parents position
/// children via [`LayoutCx::place_child`](crate::widget::LayoutCx::place_child).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxConstraints {
    min: Size,
    max: Size,
}

impl BoxConstraints {
    /// Create constraints clamped so `0.0 <= min <= max`.
    pub fn new(min: Size, max: Size) -> Self {
        let max_w = sanitize_max(max.width);
        let max_h = sanitize_max(max.height);
        let min_w = sanitize_non_negative(min.width).min(max_w);
        let min_h = sanitize_non_negative(min.height).min(max_h);
        Self {
            min: Size::new(min_w, min_h),
            max: Size::new(max_w, max_h),
        }
    }

    /// Exact constraints requiring the widget to take `size`.
    pub fn tight(size: Size) -> Self {
        let w = sanitize_non_negative(size.width);
        let h = sanitize_non_negative(size.height);
        let exact = Size::new(w, h);
        Self {
            min: exact,
            max: exact,
        }
    }

    /// Loose constraints allowing any size from zero up to `max`.
    pub fn loose(max: Size) -> Self {
        Self::new(Size::ZERO, max)
    }

    /// Completely unconstrained bounds (`0.0..=INFINITY` on both axes).
    pub const fn unbounded() -> Self {
        Self {
            min: Size::ZERO,
            max: Size::new(f64::INFINITY, f64::INFINITY),
        }
    }

    /// The minimum allowed size.
    pub const fn min(self) -> Size {
        self.min
    }

    /// The maximum allowed size (may contain `f64::INFINITY`).
    pub const fn max(self) -> Size {
        self.max
    }

    /// Whether both width and height are pinned to a single exact value.
    pub fn is_tight(self) -> bool {
        self.min == self.max
    }

    /// Whether the maximum width is finite.
    pub fn has_bounded_width(self) -> bool {
        self.max.width.is_finite()
    }

    /// Whether the maximum height is finite.
    pub fn has_bounded_height(self) -> bool {
        self.max.height.is_finite()
    }

    /// Relax minimum bounds to zero while preserving maximum bounds.
    pub const fn loosen(self) -> Self {
        Self {
            min: Size::ZERO,
            max: self.max,
        }
    }

    /// Shrink both `min` and `max` by `insets` (clamped at zero).
    pub fn deflate(self, insets: EdgeInsets) -> Self {
        let h = insets.horizontal();
        let v = insets.vertical();
        let max_w = if self.max.width.is_finite() {
            (self.max.width - h).max(0.0)
        } else {
            f64::INFINITY
        };
        let max_h = if self.max.height.is_finite() {
            (self.max.height - v).max(0.0)
        } else {
            f64::INFINITY
        };
        let min_w = (self.min.width - h).max(0.0).min(max_w);
        let min_h = (self.min.height - v).max(0.0).min(max_h);
        Self {
            min: Size::new(min_w, min_h),
            max: Size::new(max_w, max_h),
        }
    }

    /// Clamp `size` to satisfy these constraints.
    pub fn constrain(self, size: Size) -> Size {
        let w = if size.width.is_finite() {
            size.width.clamp(self.min.width, self.max.width)
        } else {
            self.min.width
        };
        let h = if size.height.is_finite() {
            size.height.clamp(self.min.height, self.max.height)
        } else {
            self.min.height
        };
        Size::new(w, h)
    }

    /// Return `max` on bounded axes and `fallback` (clamped) on unbounded axes.
    pub fn fill_or(self, fallback: Size) -> Size {
        let w = if self.has_bounded_width() {
            self.max.width
        } else {
            self.constrain(fallback).width
        };
        let h = if self.has_bounded_height() {
            self.max.height
        } else {
            self.constrain(fallback).height
        };
        Size::new(w, h)
    }
}

fn sanitize_non_negative(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

fn sanitize_max(value: f64) -> f64 {
    if value.is_nan() || value < 0.0 {
        0.0
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tight_constraints_pin_size() {
        let bc = BoxConstraints::tight(Size::new(100.0, 40.0));
        assert!(bc.is_tight());
        assert_eq!(bc.constrain(Size::ZERO), Size::new(100.0, 40.0));
        assert_eq!(
            bc.constrain(Size::new(500.0, 500.0)),
            Size::new(100.0, 40.0)
        );
    }

    #[test]
    fn deflate_subtracts_insets_and_preserves_infinity() {
        let tight = BoxConstraints::tight(Size::new(100.0, 80.0));
        assert_eq!(
            tight.deflate(EdgeInsets::all(10.0)),
            BoxConstraints::tight(Size::new(80.0, 60.0))
        );

        let unbounded = BoxConstraints::unbounded().deflate(EdgeInsets::all(12.0));
        assert!(!unbounded.has_bounded_width());
        assert!(!unbounded.has_bounded_height());
    }

    #[test]
    fn fill_or_uses_bounded_axes_and_fallback_for_unbounded() {
        let mixed = BoxConstraints::new(Size::ZERO, Size::new(200.0, f64::INFINITY));
        assert_eq!(mixed.fill_or(Size::new(50.0, 30.0)), Size::new(200.0, 30.0));
    }

    #[test]
    fn edge_insets_from_scalar_and_pair() {
        assert_eq!(EdgeInsets::from(16.0), EdgeInsets::all(16.0));
        assert_eq!(
            EdgeInsets::from((16.0, 10.0)),
            EdgeInsets::symmetric(16.0, 10.0)
        );
    }
}
