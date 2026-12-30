//! Frame submission descriptor and renderer backend capability metadata.

use opale_platform::PhysicalSize;
use opale_scene::{Color, Rect, Scene};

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
    /// Largest surface or offscreen target size the backend supports, if bounded.
    pub max_surface_size: Option<PhysicalSize>,
}

/// A single frame description passed to [`Renderer::render`](crate::Renderer::render).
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
