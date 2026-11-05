//! Resource handles, image pixel buffers, and shaped glyph records for `opale-scene`.

use std::sync::Arc;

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
