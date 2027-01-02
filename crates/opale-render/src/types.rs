//! Render target identifiers, readback images, backend capability metadata, and frame descriptors.

use opale_platform::PhysicalSize;
use opale_scene::{Color, Rect, Scene};

/// Identifier for a window-backed surface owned by a [`Renderer`](crate::Renderer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceId(u64);

impl SurfaceId {
    /// Create a surface identifier from a backend-defined value.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The backend-defined value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Identifier for an offscreen render target owned by a [`Renderer`](crate::Renderer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OffscreenId(u64);

impl OffscreenId {
    /// Create an offscreen target identifier from a backend-defined value.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The backend-defined value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// The destination target for a [`Renderer::render`](crate::Renderer::render) call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderTarget {
    /// A native OS window surface.
    Window(SurfaceId),
    /// A headless offscreen target supporting pixel readback.
    Offscreen(OffscreenId),
}

/// Premultiplied RGBA8 pixel buffer read back from an [`OffscreenId`] target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl RgbaImage {
    /// Construct an RGBA8 readback image from dimensions and raw premultiplied bytes.
    ///
    /// Returns `None` if `pixels.len()` does not equal `width * height * 4`.
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if pixels.len() != expected {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Image width in physical pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Image height in physical pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Raw premultiplied RGBA8 bytes in row-major order.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Fetch the premultiplied `[r, g, b, a]` pixel at `(x, y)`, if in bounds.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        Some([
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        ])
    }
}

/// Optional features and limits reported by a [`Renderer`](crate::Renderer) backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// Whether the backend honors [`Frame::damage`] for partial redraws.
    pub partial_damage: bool,
    /// Whether the backend supports [`Renderer::create_offscreen`](crate::Renderer::create_offscreen)
    /// and [`Renderer::readback_rgba`](crate::Renderer::readback_rgba).
    pub offscreen_readback: bool,
    /// Whether the backend uses GPU hardware acceleration.
    pub hardware_accelerated: bool,
    /// Whether window surfaces preserve per-pixel alpha transparency on presentation.
    ///
    /// Software presenters such as `softbuffer` (`0RGB`) report `false`.
    pub transparent_surface: bool,
    /// Largest surface or offscreen target size the backend supports, if bounded.
    pub max_surface_size: Option<PhysicalSize>,
}

/// A single frame description passed to [`Renderer::render`](crate::Renderer::render).
///
/// ## Cross-Backend Contract
/// - **Color & blending**: sRGB premultiplied alpha compositing (`SrcOver` default).
/// - **Scale**: `scene` is recorded in logical pixels and scaled uniformly by
///   `scale_factor` (non-finite or `<= 0.0` values fall back to `1.0`).
/// - **Damage**:
///   - `None`: clear the entire target to `clear.unwrap_or(Color::TRANSPARENT)` and
///     rasterize the full `scene`.
///   - `Some(&[])` (or all rects empty after clamping): no-op preserving target pixels.
///   - `Some(rects)`: outward-round each logical rect (`floor` min, `ceil` max) into
///     clamped physical pixels, clear only those pixels to `clear.unwrap_or(Color::TRANSPARENT)`,
///     rasterize `scene` clipped to those pixels, and preserve pixels outside `rects` untouched.
///     Result inside `rects` must match a full-frame render (`damage: None`).
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// Display list to render.
    pub scene: &'a Scene,
    /// Damaged logical rectangles; `None` means the entire target must be rendered.
    pub damage: Option<&'a [Rect]>,
    /// Logical-to-physical scale factor (must be finite and positive).
    pub scale_factor: f64,
    /// Optional sRGB clear color applied before replaying `scene`.
    ///
    /// When `None`, full-frame renderers clear the target to transparent black
    /// before rasterizing `scene` so stale pixels from previous frames never ghost.
    pub clear: Option<Color>,
}

impl<'a> Frame<'a> {
    /// Create a frame descriptor referencing `scene`.
    pub const fn new(
        scene: &'a Scene,
        damage: Option<&'a [Rect]>,
        scale_factor: f64,
        clear: Option<Color>,
    ) -> Self {
        Self {
            scene,
            damage,
            scale_factor,
            clear,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_ids_round_trip() {
        assert_eq!(SurfaceId::new(7).get(), 7);
        assert_eq!(OffscreenId::new(9).get(), 9);
    }
}
