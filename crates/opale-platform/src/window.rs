//! Window identifiers, viewports, descriptors, and native handle contracts.

use kurbo::{Point, Size};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

/// A stable identifier for a window managed across the host and engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(u64);

impl WindowId {
    /// Create a window identifier from a raw value.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// Return the underlying raw identifier value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A size in physical device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PhysicalSize {
    width: u32,
    height: u32,
}

impl PhysicalSize {
    /// Create a physical size from pixel dimensions.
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

    /// Whether either dimension is zero.
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// The drawable area and DPI scale of a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    physical_size: PhysicalSize,
    scale_factor: f64,
}

impl Viewport {
    /// Create a viewport from a physical pixel size and scale factor.
    ///
    /// A non-positive or non-finite scale factor falls back to `1.0`.
    pub fn new(physical_size: PhysicalSize, scale_factor: f64) -> Self {
        // 防御异常 DPI 上报, 避免后续除法产生 NaN 或无穷大.
        let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        Self {
            physical_size,
            scale_factor,
        }
    }

    /// The physical pixel size of the drawable area.
    pub const fn physical_size(self) -> PhysicalSize {
        self.physical_size
    }

    /// The logical-to-physical scale factor (physical pixels per logical pixel).
    pub const fn scale_factor(self) -> f64 {
        self.scale_factor
    }

    /// The size of the drawable area in logical pixels.
    pub fn logical_size(self) -> Size {
        Size::new(
            f64::from(self.physical_size.width) / self.scale_factor,
            f64::from(self.physical_size.height) / self.scale_factor,
        )
    }

    /// Convert a physical pixel coordinate into logical pixels.
    pub fn to_logical_point(self, x: f64, y: f64) -> Point {
        Point::new(x / self.scale_factor, y / self.scale_factor)
    }

    /// Convert a logical pixel size into rounded physical pixels.
    pub fn to_physical_size(self, logical: Size) -> PhysicalSize {
        let width = sanitize_dimension(logical.width) * self.scale_factor;
        let height = sanitize_dimension(logical.height) * self.scale_factor;
        PhysicalSize::new(
            width.round().clamp(0.0, f64::from(u32::MAX)) as u32,
            height.round().clamp(0.0, f64::from(u32::MAX)) as u32,
        )
    }
}

/// Declarative attributes used when creating a new window.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowDescriptor {
    title: String,
    size: Size,
    min_size: Option<Size>,
    max_size: Option<Size>,
    resizable: bool,
    decorations: bool,
    transparent: bool,
    visible: bool,
}

impl WindowDescriptor {
    /// Create a descriptor with default window attributes.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the window title.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Set the initial inner size in logical pixels.
    pub fn with_size(mut self, width: f64, height: f64) -> Self {
        self.size = Size::new(sanitize_dimension(width), sanitize_dimension(height));
        self
    }

    /// Set the minimum inner size in logical pixels.
    pub fn with_min_size(mut self, width: f64, height: f64) -> Self {
        self.min_size = Some(Size::new(
            sanitize_dimension(width),
            sanitize_dimension(height),
        ));
        self
    }

    /// Set the maximum inner size in logical pixels.
    pub fn with_max_size(mut self, width: f64, height: f64) -> Self {
        self.max_size = Some(Size::new(
            sanitize_dimension(width),
            sanitize_dimension(height),
        ));
        self
    }

    /// Set whether the user can resize the window.
    pub fn with_resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Set whether OS window decorations (titlebar and borders) are enabled.
    pub fn with_decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self
    }

    /// Set whether the window background may be transparent.
    pub fn with_transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    /// Set whether the window is initially visible.
    pub fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// The window title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The requested initial inner size in logical pixels.
    pub const fn size(&self) -> Size {
        self.size
    }

    /// The optional minimum inner size in logical pixels.
    pub const fn min_size(&self) -> Option<Size> {
        self.min_size
    }

    /// The optional maximum inner size in logical pixels.
    pub const fn max_size(&self) -> Option<Size> {
        self.max_size
    }

    /// Whether the window can be resized by the user.
    pub const fn resizable(&self) -> bool {
        self.resizable
    }

    /// Whether OS window decorations are enabled.
    pub const fn decorations(&self) -> bool {
        self.decorations
    }

    /// Whether the window background may be transparent.
    pub const fn transparent(&self) -> bool {
        self.transparent
    }

    /// Whether the window is initially visible.
    pub const fn visible(&self) -> bool {
        self.visible
    }
}

impl Default for WindowDescriptor {
    fn default() -> Self {
        Self {
            title: "Opale".to_owned(),
            size: Size::new(800.0, 600.0),
            min_size: None,
            max_size: None,
            resizable: true,
            decorations: true,
            transparent: false,
            visible: true,
        }
    }
}

/// A native window handle capable of backing a render surface.
///
/// Hosts pass `Arc<dyn NativeWindow>` to the composition root and renderer so
/// concrete window types (such as `winit::window::Window`) never leak across
/// crate boundaries.
pub trait NativeWindow: HasWindowHandle + HasDisplayHandle {}

impl<T: HasWindowHandle + HasDisplayHandle + ?Sized> NativeWindow for T {}

fn sanitize_dimension(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_id_preserves_raw_value_and_order() {
        assert_eq!(WindowId::new(42).get(), 42);
        assert!(WindowId::new(1) < WindowId::new(2));
    }

    #[test]
    fn physical_size_reports_empty_when_zero() {
        assert!(PhysicalSize::new(0, 100).is_empty());
        assert!(PhysicalSize::new(100, 0).is_empty());
        assert!(PhysicalSize::default().is_empty());
        assert!(!PhysicalSize::new(1, 1).is_empty());
    }

    #[test]
    fn viewport_converts_between_logical_and_physical_coordinates() {
        let viewport = Viewport::new(PhysicalSize::new(300, 150), 1.5);

        assert_eq!(viewport.physical_size(), PhysicalSize::new(300, 150));
        assert_eq!(viewport.logical_size(), Size::new(200.0, 100.0));
        assert_eq!(
            viewport.to_logical_point(45.0, 30.0),
            Point::new(30.0, 20.0)
        );
        assert_eq!(
            viewport.to_physical_size(Size::new(100.0, 50.0)),
            PhysicalSize::new(150, 75)
        );
    }

    #[test]
    fn viewport_falls_back_on_invalid_scale_factors() {
        for invalid in [0.0, -2.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let viewport = Viewport::new(PhysicalSize::new(100, 50), invalid);
            assert_eq!(viewport.scale_factor(), 1.0);
            assert_eq!(viewport.logical_size(), Size::new(100.0, 50.0));
        }
    }

    #[test]
    fn window_descriptor_defaults_and_builder() {
        let default = WindowDescriptor::new();
        assert_eq!(default.title(), "Opale");
        assert_eq!(default.size(), Size::new(800.0, 600.0));
        assert_eq!(default.min_size(), None);
        assert_eq!(default.max_size(), None);
        assert!(default.resizable());
        assert!(default.decorations());
        assert!(!default.transparent());
        assert!(default.visible());

        let custom = WindowDescriptor::new()
            .with_title("Demo")
            .with_size(1280.0, 720.0)
            .with_min_size(320.0, 240.0)
            .with_max_size(1920.0, 1080.0)
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false);

        assert_eq!(custom.title(), "Demo");
        assert_eq!(custom.size(), Size::new(1280.0, 720.0));
        assert_eq!(custom.min_size(), Some(Size::new(320.0, 240.0)));
        assert_eq!(custom.max_size(), Some(Size::new(1920.0, 1080.0)));
        assert!(!custom.resizable());
        assert!(!custom.decorations());
        assert!(custom.transparent());
        assert!(!custom.visible());
    }

    #[test]
    fn window_descriptor_sanitizes_negative_and_non_finite_dimensions() {
        let descriptor = WindowDescriptor::new().with_size(-10.0, f64::NAN);
        assert_eq!(descriptor.size(), Size::ZERO);
    }
}
