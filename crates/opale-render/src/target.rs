//! Window surface and offscreen render target identifiers and sizes.

use opale_platform::PhysicalSize;

/// Physical dimensions of a render surface or offscreen target, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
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
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

impl From<PhysicalSize> for SurfaceSize {
    fn from(size: PhysicalSize) -> Self {
        Self::new(size.width(), size.height())
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_size_converts_from_physical_size_and_reports_empty() {
        let size = SurfaceSize::from(PhysicalSize::new(640, 480));
        assert_eq!(size, SurfaceSize::new(640, 480));
        assert!(!size.is_empty());
        assert!(SurfaceSize::default().is_empty());
        assert!(SurfaceSize::new(0, 1).is_empty());
        assert!(SurfaceSize::new(1, 0).is_empty());
        assert_eq!(SurfaceId::new(7).get(), 7);
        assert_eq!(OffscreenId::new(9).get(), 9);
    }
}
