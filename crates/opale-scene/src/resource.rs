//! Resource handles, image pixel buffers, and shaped glyph records for `opale-scene`.

use std::fmt;
use std::sync::Arc;

use kurbo::Affine;

struct SharedBytes(Arc<[u8]>);

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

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

/// Immutable font binary payload shared across threads with zero byte copies.
///
/// Wraps raw OpenType/TrueType bytes (`ttf`, `otf`, `ttc`, `otc`) together with
/// a zero-based face `index` for font collections. Backed by a shared byte owner
/// so text engines (e.g. `parley::fontique::Blob`) and renderers (`peniko::Blob`)
/// share the exact same underlying buffer without copying multi-megabyte font files.
#[derive(Clone)]
pub struct FontData {
    bytes: Arc<dyn AsRef<[u8]> + Send + Sync>,
    index: u32,
}

impl FontData {
    /// Create validated font data from raw bytes and a face index.
    ///
    /// Returns `None` if `bytes` is empty.
    pub fn new(bytes: impl Into<Arc<[u8]>>, index: u32) -> Option<Self> {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return None;
        }
        Some(Self {
            bytes: Arc::new(SharedBytes(bytes)),
            index,
        })
    }

    /// Create validated font data from any thread-safe shared byte buffer without copying.
    ///
    /// Returns `None` if the underlying byte slice is empty.
    pub fn from_shared(bytes: Arc<dyn AsRef<[u8]> + Send + Sync>, index: u32) -> Option<Self> {
        if bytes.as_ref().as_ref().is_empty() {
            return None;
        }
        Some(Self { bytes, index })
    }

    /// Clone the underlying shared byte owner for zero-copy backend wrappers (such as `peniko::Blob`).
    pub fn shared_bytes(&self) -> Arc<dyn AsRef<[u8]> + Send + Sync> {
        Arc::clone(&self.bytes)
    }

    /// Borrow the raw font byte slice.
    pub fn as_slice(&self) -> &[u8] {
        self.bytes.as_ref().as_ref()
    }

    /// Zero-based face index inside a TrueType/OpenType font collection.
    pub const fn index(&self) -> u32 {
        self.index
    }
}

impl PartialEq for FontData {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && self.as_slice() == other.as_slice()
    }
}

impl Eq for FontData {}

impl fmt::Debug for FontData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontData")
            .field("len", &self.as_slice().len())
            .field("index", &self.index)
            .finish()
    }
}

/// Optional shaping and rasterization parameters for [`Scene::draw_glyph_run_with`](crate::Scene::draw_glyph_run_with).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlyphRunOptions<'a> {
    /// Normalized variable-font axis coordinates in F2Dot14 (`i16`) units.
    pub normalized_coords: &'a [i16],
    /// Optional per-glyph transform (for example, synthetic oblique skew).
    pub glyph_transform: Option<Affine>,
    /// Whether glyph hinting should be applied when supported by the backend.
    pub hint: bool,
}

impl<'a> GlyphRunOptions<'a> {
    /// Create default glyph run options (no variation coordinates, no glyph transform, hinting disabled).
    pub const fn new() -> Self {
        Self {
            normalized_coords: &[],
            glyph_transform: None,
            hint: false,
        }
    }

    /// Set normalized variable-font axis coordinates in F2Dot14 (`i16`) units.
    pub const fn with_normalized_coords(mut self, normalized_coords: &'a [i16]) -> Self {
        self.normalized_coords = normalized_coords;
        self
    }

    /// Set an optional per-glyph transform (such as synthetic italic skew).
    pub const fn with_glyph_transform(mut self, transform: Affine) -> Self {
        self.glyph_transform = Some(transform);
        self
    }

    /// Enable or disable backend glyph hinting.
    pub const fn with_hint(mut self, hint: bool) -> Self {
        self.hint = hint;
        self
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
