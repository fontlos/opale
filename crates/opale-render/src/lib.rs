//! Renderer contract for Opale.
//!
//! A renderer consumes a [`Scene`] display list and renders it into either a
//! native window surface ([`RenderTarget::Window`]) or an offscreen pixel
//! buffer ([`RenderTarget::Offscreen`]). Backends (CPU, GPU, Web) implement
//! [`Renderer`].

use std::error::Error;
use std::fmt;
use std::sync::Arc;

use opale_scene::{Color, ImageData, ImageId, Rect, Scene};

pub use opale_platform::NativeWindow;

/// Physical dimensions of a render surface or offscreen target, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceSize {
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
}

impl SurfaceSize {
    /// Create a surface size from physical pixel dimensions.
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Whether either dimension is zero.
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// Identifier for a window-backed surface owned by a [`Renderer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceId(u64);

impl SurfaceId {
    /// Create a surface identifier from a backend-defined value.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The backend-defined value.
    pub const fn get(&self) -> u64 {
        self.0
    }
}

/// Identifier for an offscreen render target owned by a [`Renderer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OffscreenId(u64);

impl OffscreenId {
    /// Create an offscreen target identifier from a backend-defined value.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The backend-defined value.
    pub const fn get(&self) -> u64 {
        self.0
    }
}

/// The destination target for a [`Renderer::render`] call.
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

/// Optional features and limits reported by a [`Renderer`] backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// Whether the backend honors [`Frame::damage`] for partial redraws.
    pub partial_damage: bool,
    /// Whether the backend supports [`Renderer::create_offscreen`] and [`Renderer::readback_rgba`].
    pub offscreen_readback: bool,
    /// Whether the backend uses GPU hardware acceleration.
    pub hardware_accelerated: bool,
    /// Largest surface or offscreen target size the backend supports, if bounded.
    pub max_surface_size: Option<SurfaceSize>,
}

/// A single frame description passed to [`Renderer::render`].
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// Display list to render.
    pub scene: &'a Scene,
    /// Damaged logical rectangles; `None` means the entire target must be rendered.
    pub damage: Option<&'a [Rect]>,
    /// Logical-to-physical scale factor (must be finite and positive).
    pub scale_factor: f64,
    /// Optional sRGB clear color applied before replaying `scene`.
    pub clear: Option<Color>,
    /// Scene revision copied automatically from `scene.revision()`.
    pub revision: u64,
}

impl<'a> Frame<'a> {
    /// Create a frame and copy `scene.revision()`.
    pub fn new(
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
            revision: scene.revision(),
        }
    }
}

/// Errors returned by a [`Renderer`].
#[derive(Debug)]
#[non_exhaustive]
pub enum RenderError {
    /// The window surface identifier is not known to this renderer.
    SurfaceNotFound(SurfaceId),
    /// The offscreen target identifier is not known to this renderer.
    OffscreenNotFound(OffscreenId),
    /// The requested target size is invalid (zero, or above backend limit).
    InvalidSurfaceSize(SurfaceSize),
    /// The backend does not support the requested operation.
    Unsupported(String),
    /// An error from the underlying graphics or presentation API.
    Backend(Box<dyn Error + Send + Sync + 'static>),
}

impl RenderError {
    /// Wrap an error from the underlying graphics API.
    pub fn backend(error: impl Into<Box<dyn Error + Send + Sync + 'static>>) -> Self {
        Self::Backend(error.into())
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SurfaceNotFound(id) => write!(f, "surface {id:?} not found"),
            Self::OffscreenNotFound(id) => write!(f, "offscreen target {id:?} not found"),
            Self::InvalidSurfaceSize(size) => {
                write!(f, "invalid surface size {}x{}", size.width, size.height)
            }
            Self::Unsupported(message) => {
                write!(f, "unsupported renderer operation: {message}")
            }
            Self::Backend(error) => write!(f, "renderer backend error: {error}"),
        }
    }
}

impl Error for RenderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Backend(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// An object-safe rendering backend contract.
///
/// The engine owns [`Scene`] recording while the composition root coordinates
/// target lifecycles, resource uploads, [`render`](Renderer::render), and
/// [`present`](Renderer::present).
pub trait Renderer {
    /// Create a surface backed by a native OS window.
    fn create_surface(
        &mut self,
        window: Arc<dyn NativeWindow>,
        size: SurfaceSize,
    ) -> Result<SurfaceId, RenderError>;

    /// Resize an existing window surface.
    fn resize_surface(&mut self, id: SurfaceId, size: SurfaceSize) -> Result<(), RenderError>;

    /// Destroy a window surface and release its presentation resources.
    fn destroy_surface(&mut self, id: SurfaceId);

    /// Create a headless offscreen render target.
    fn create_offscreen(&mut self, size: SurfaceSize) -> Result<OffscreenId, RenderError>;

    /// Resize an existing offscreen render target.
    fn resize_offscreen(&mut self, id: OffscreenId, size: SurfaceSize) -> Result<(), RenderError>;

    /// Read back rendered premultiplied RGBA8 pixels from an offscreen target.
    fn readback_rgba(&self, id: OffscreenId) -> Result<RgbaImage, RenderError>;

    /// Destroy an offscreen render target and release its resources.
    fn destroy_offscreen(&mut self, id: OffscreenId);

    /// Upload or replace an image resource identified by `id`.
    fn upload_image(&mut self, id: ImageId, image: &ImageData) -> Result<(), RenderError>;

    /// Drop a previously uploaded image resource. Unknown ids are ignored.
    fn drop_image(&mut self, id: ImageId);

    /// Render a frame into `target` without presenting it.
    fn render(&mut self, target: RenderTarget, frame: &Frame<'_>) -> Result<(), RenderError>;

    /// Present the last rendered frame of a window surface.
    fn present(&mut self, id: SurfaceId) -> Result<(), RenderError>;

    /// Query backend capabilities and limits.
    fn capabilities(&self) -> Capabilities;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_size_reports_empty() {
        assert!(SurfaceSize::new(0, 1).is_empty());
        assert!(SurfaceSize::new(1, 0).is_empty());
        assert!(!SurfaceSize::new(1, 1).is_empty());
    }

    #[test]
    fn rgba_image_validates_length_and_indexes_pixels() {
        assert!(RgbaImage::new(2, 2, vec![0; 12]).is_none());
        let img = RgbaImage::new(2, 1, vec![10, 20, 30, 255, 40, 50, 60, 128])
            .expect("2x1 RGBA8 needs 8 bytes");
        assert_eq!(img.width(), 2);
        assert_eq!(img.height(), 1);
        assert_eq!(img.pixel(0, 0), Some([10, 20, 30, 255]));
        assert_eq!(img.pixel(1, 0), Some([40, 50, 60, 128]));
        assert_eq!(img.pixel(2, 0), None);
    }

    #[test]
    fn frame_new_copies_scene_revision_and_multi_damage() {
        let mut scene = Scene::new();
        scene.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::BLACK);
        let rects = [
            Rect::new(0.0, 0.0, 4.0, 4.0),
            Rect::new(6.0, 6.0, 10.0, 10.0),
        ];

        let frame = Frame::new(&scene, Some(&rects), 2.0, Some(Color::WHITE));

        assert_eq!(frame.revision, scene.revision());
        assert_eq!(frame.scale_factor, 2.0);
        assert_eq!(frame.damage.map(|d| d.len()), Some(2));
    }

    #[test]
    fn backend_error_keeps_source() {
        let error = RenderError::backend(std::io::Error::other("boom"));

        assert!(std::error::Error::source(&error).is_some());
        assert!(error.to_string().contains("boom"));
    }

    #[test]
    fn renderer_is_object_safe() {
        struct MockRenderer;

        impl Renderer for MockRenderer {
            fn create_surface(
                &mut self,
                _window: Arc<dyn NativeWindow>,
                _size: SurfaceSize,
            ) -> Result<SurfaceId, RenderError> {
                Ok(SurfaceId::new(1))
            }

            fn resize_surface(
                &mut self,
                _id: SurfaceId,
                _size: SurfaceSize,
            ) -> Result<(), RenderError> {
                Ok(())
            }

            fn destroy_surface(&mut self, _id: SurfaceId) {}

            fn create_offscreen(&mut self, _size: SurfaceSize) -> Result<OffscreenId, RenderError> {
                Ok(OffscreenId::new(1))
            }

            fn resize_offscreen(
                &mut self,
                _id: OffscreenId,
                _size: SurfaceSize,
            ) -> Result<(), RenderError> {
                Ok(())
            }

            fn readback_rgba(&self, _id: OffscreenId) -> Result<RgbaImage, RenderError> {
                Ok(RgbaImage::new(0, 0, Vec::new()).expect("0x0 image is valid"))
            }

            fn destroy_offscreen(&mut self, _id: OffscreenId) {}

            fn upload_image(
                &mut self,
                _id: ImageId,
                _image: &ImageData,
            ) -> Result<(), RenderError> {
                Ok(())
            }

            fn drop_image(&mut self, _id: ImageId) {}

            fn render(
                &mut self,
                _target: RenderTarget,
                _frame: &Frame<'_>,
            ) -> Result<(), RenderError> {
                Ok(())
            }

            fn present(&mut self, _id: SurfaceId) -> Result<(), RenderError> {
                Ok(())
            }

            fn capabilities(&self) -> Capabilities {
                Capabilities::default()
            }
        }

        let renderer: Box<dyn Renderer> = Box::new(MockRenderer);
        assert!(!renderer.capabilities().partial_damage);
    }
}
