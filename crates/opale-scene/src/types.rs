//! Primitive handles, image buffers, shadows, clips, and layer descriptors for `opale-scene`.

use std::sync::Arc;

use kurbo::{Rect, RoundedRect, Vec2};
use peniko::{BlendMode, Color};

/// An index referencing a [`BezPath`](kurbo::BezPath) stored in a scene's path pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PathId(u32);

impl PathId {
    /// Create a path identifier from a pool index.
    pub(crate) const fn new(index: u32) -> Self {
        Self(index)
    }

    /// Return the underlying pool index.
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// An opaque identifier for an image resource uploaded to a renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImageId(u64);

impl ImageId {
    /// Create an image identifier from a raw value.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// Return the underlying raw identifier value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Immutable RGBA8 sRGB image pixel buffer shared across threads.
///
/// Pixels are stored in row-major order as straight (non-premultiplied) RGBA8
/// bytes with total length `width * height * 4`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageData {
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
}

impl ImageData {
    /// Create validated RGBA8 image data.
    ///
    /// Returns `None` if `width == 0`, `height == 0`, or `pixels.len()` does
    /// not match `width * height * 4`.
    pub fn new(width: u32, height: u32, pixels: impl Into<Arc<[u8]>>) -> Option<Self> {
        let pixels = pixels.into();
        let expected_len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if expected_len == 0 || pixels.len() != expected_len {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Image width in pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Image height in pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Straight RGBA8 pixel bytes in row-major order.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

/// An opaque identifier for a font resource registered with a renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontId(u64);

impl FontId {
    /// Create a font identifier from a raw value.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// Return the underlying raw identifier value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A shaped glyph positioned in logical coordinates relative to its run origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedGlyph {
    /// Font-specific glyph index.
    pub id: u32,
    /// Horizontal offset in logical pixels.
    pub x: f32,
    /// Vertical baseline offset in logical pixels.
    pub y: f32,
}

/// A drop or inset shadow attached to a rounded rectangle.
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
        Self {
            offset,
            blur_radius: blur_radius.max(0.0),
            spread_radius: 0.0,
            color,
            inset: false,
        }
    }

    /// Set the spread radius in logical pixels.
    pub fn with_spread(mut self, spread_radius: f64) -> Self {
        self.spread_radius = spread_radius;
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
