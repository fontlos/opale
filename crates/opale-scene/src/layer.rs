//! Compositing layers, clipping shapes, and box shadows for `opale-scene`.

use kurbo::{Rect, RoundedRect, Vec2};
use peniko::{BlendMode, Color};

use crate::resource::PathId;

/// A drop or inset shadow attached to a rounded rectangle.
///
/// ## Cross-Backend Semantics
/// - `spread_radius` expands (outer) or contracts (inner) the base box and corner radii
///   before blurring.
/// - `blur_radius` maps to Gaussian standard deviation `std_dev = blur_radius * 0.5`
///   (matching CSS `box-shadow`).
/// - When `blur_radius == 0.0`, backends render exact per-corner radii without blur.
/// - When `blur_radius > 0.0`, backends may use the average corner radius for analytical
///   Gaussian blurred rounded-rect evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow {
    /// Shadow offset relative to the box in logical pixels.
    pub offset: Vec2,
    /// Gaussian blur radius in logical pixels (non-negative).
    pub blur_radius: f64,
    /// Expansion (positive) or contraction (negative) before blurring.
    pub spread_radius: f64,
    /// Shadow color in sRGB.
    pub color: Color,
    /// Whether the shadow is drawn inside the box rather than outside.
    pub inset: bool,
}

impl BoxShadow {
    /// Create an outer drop shadow with zero spread.
    pub fn new(offset: Vec2, blur_radius: f64, color: Color) -> Self {
        let blur_radius = if blur_radius.is_finite() {
            blur_radius.max(0.0)
        } else {
            0.0
        };
        Self {
            offset,
            blur_radius,
            spread_radius: 0.0,
            color,
            inset: false,
        }
    }

    /// Shorthand for an outer drop shadow with `(x, y)` offset, `blur_radius`, and `color`.
    pub fn drop(x: f64, y: f64, blur_radius: f64, color: Color) -> Self {
        Self::new(Vec2::new(x, y), blur_radius, color)
    }

    /// Set the spread radius in logical pixels.
    pub fn with_spread(mut self, spread_radius: f64) -> Self {
        self.spread_radius = if spread_radius.is_finite() {
            spread_radius
        } else {
            0.0
        };
        self
    }

    /// Mark whether the shadow should render as an inset shadow.
    pub fn with_inset(mut self, inset: bool) -> Self {
        self.inset = inset;
        self
    }
}

/// A clipping shape applied by a compositing [`Layer`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ClipShape {
    /// Do not clip children.
    #[default]
    None,
    /// Clip to an axis-aligned rectangle.
    Rect(Rect),
    /// Clip to a rounded rectangle.
    RoundedRect(RoundedRect),
    /// Clip to a path stored in the scene's path pool.
    Path(PathId),
}

/// Compositing parameters for a `PushLayer` / `PopLayer` scope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// Optional clipping region applied to the layer's contents.
    pub clip: ClipShape,
    /// Group opacity clamped to `0.0..=1.0`.
    pub opacity: f32,
    /// Blend mode used when compositing this layer onto its backdrop.
    pub blend_mode: BlendMode,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            clip: ClipShape::None,
            opacity: 1.0,
            blend_mode: BlendMode::default(),
        }
    }
}

impl Layer {
    /// Create a default pass-through layer (`ClipShape::None`, `opacity = 1.0`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a layer clipping to `rect`.
    pub fn clip_rect(rect: Rect) -> Self {
        Self {
            clip: ClipShape::Rect(rect),
            ..Self::default()
        }
    }

    /// Create a layer clipping to `rrect`.
    pub fn clip_rounded_rect(rrect: RoundedRect) -> Self {
        Self {
            clip: ClipShape::RoundedRect(rrect),
            ..Self::default()
        }
    }

    /// Set the clipping shape.
    pub fn with_clip(mut self, clip: ClipShape) -> Self {
        self.clip = clip;
        self
    }

    /// Set the group opacity (clamped to `0.0..=1.0`).
    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self
    }

    /// Set the compositing blend mode.
    pub fn with_blend_mode(mut self, blend_mode: BlendMode) -> Self {
        self.blend_mode = blend_mode;
        self
    }
}
