//! Viewport and physical size types.

use kurbo::Size;

/// A size in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PhysicalSize {
    width: u32,
    height: u32,
}

impl PhysicalSize {
    /// Create a physical size.
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// The width in physical pixels.
    pub const fn width(self) -> u32 {
        self.width
    }

    /// The height in physical pixels.
    pub const fn height(self) -> u32 {
        self.height
    }
}

/// The window's drawable area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    size: PhysicalSize,
    scale_factor: f64,
}

impl Viewport {
    /// Create a viewport.
    ///
    /// A non-positive or non-finite scale factor falls back to `1.0`.
    pub fn new(size: PhysicalSize, scale_factor: f64) -> Self {
        let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        Self { size, scale_factor }
    }

    /// The physical size.
    pub const fn size(self) -> PhysicalSize {
        self.size
    }

    /// The scale factor (physical pixels per logical pixel).
    pub const fn scale_factor(self) -> f64 {
        self.scale_factor
    }

    /// The size in logical pixels.
    pub fn logical_size(self) -> Size {
        Size::new(
            f64::from(self.size.width) / self.scale_factor,
            f64::from(self.size.height) / self.scale_factor,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_to_logical_pixels() {
        let viewport = Viewport::new(PhysicalSize::new(200, 100), 2.0);
        assert_eq!(viewport.logical_size(), Size::new(100.0, 50.0));
    }

    #[test]
    fn rejects_invalid_scale_factors() {
        assert_eq!(
            Viewport::new(PhysicalSize::new(10, 10), 0.0).scale_factor(),
            1.0
        );
        assert_eq!(
            Viewport::new(PhysicalSize::new(10, 10), f64::NAN).scale_factor(),
            1.0
        );
    }
}
