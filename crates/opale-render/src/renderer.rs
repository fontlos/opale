//! Object-safe [`Renderer`] backend trait and contract unit tests.

use std::sync::Arc;

use opale_platform::{NativeWindow, PhysicalSize};
use opale_scene::resource::{FontData, FontId, ImageData, ImageId};

use crate::{Capabilities, Frame, OffscreenId, RenderError, RenderTarget, RgbaImage, SurfaceId};

/// An object-safe rendering backend contract.
///
/// The engine owns [`Scene`](opale_scene::Scene) recording while the
/// composition root coordinates target lifecycles, resource uploads,
/// [`render`](Renderer::render), and [`present`](Renderer::present).
///
/// ## Behavioral Invariants
/// - **Pixel formats**: [`ImageData`] uploads are straight (non-premultiplied) sRGB RGBA8;
///   [`readback_rgba`](Self::readback_rgba) returns premultiplied sRGB RGBA8.
/// - **Zero-size targets**: Creating or resizing a target with `0` width or height succeeds;
///   rendering into it is a no-op and offscreen readback returns an empty [`RgbaImage`].
/// - **Resource safety**: Re-uploading an existing [`ImageId`] or [`FontId`] replaces it;
///   referencing an unknown or dropped resource in a [`Scene`](opale_scene::Scene) must be
///   safely skipped without panicking.
/// - **Multi-buffer presentation**: Backends supporting [`Capabilities::partial_damage`] must
///   account for presentation buffer age and fall back to full presentation whenever the OS
///   backbuffer does not match the immediately preceding frame.
pub trait Renderer {
    /// Create a surface backed by a native OS window.
    fn create_surface(
        &mut self,
        window: Arc<dyn NativeWindow>,
        size: PhysicalSize,
    ) -> Result<SurfaceId, RenderError>;

    /// Resize an existing window surface.
    fn resize_surface(&mut self, id: SurfaceId, size: PhysicalSize) -> Result<(), RenderError>;

    /// Destroy a window surface and release its presentation resources.
    fn destroy_surface(&mut self, id: SurfaceId);

    /// Create a headless offscreen render target.
    fn create_offscreen(&mut self, size: PhysicalSize) -> Result<OffscreenId, RenderError>;

    /// Resize an existing offscreen render target.
    fn resize_offscreen(&mut self, id: OffscreenId, size: PhysicalSize) -> Result<(), RenderError>;

    /// Read back rendered premultiplied RGBA8 pixels from an offscreen target.
    fn readback_rgba(&self, id: OffscreenId) -> Result<RgbaImage, RenderError>;

    /// Destroy an offscreen render target and release its resources.
    fn destroy_offscreen(&mut self, id: OffscreenId);

    /// Upload or replace an image resource identified by `id`.
    fn upload_image(&mut self, id: ImageId, image: &ImageData) -> Result<(), RenderError>;

    /// Drop a previously uploaded image resource. Unknown ids are ignored.
    fn drop_image(&mut self, id: ImageId);

    /// Upload or replace a font resource identified by `id`.
    fn upload_font(&mut self, id: FontId, font: &FontData) -> Result<(), RenderError>;

    /// Drop a previously uploaded font resource. Unknown ids are ignored.
    fn drop_font(&mut self, id: FontId);

    /// Render a frame into `target` without presenting it.
    fn render(&mut self, target: RenderTarget, frame: &Frame<'_>) -> Result<(), RenderError>;

    /// Present the last rendered frame of a window surface.
    fn present(&mut self, id: SurfaceId) -> Result<(), RenderError>;

    /// Query backend capabilities and limits.
    fn capabilities(&self) -> Capabilities;

    /// Hint that the application is idle or suspended so the backend may release
    /// oversized scratch buffers or transient recording caches without invalidating
    /// live surfaces, offscreen targets, or uploaded resources.
    fn trim_idle(&mut self) {}
}

impl<R: Renderer + ?Sized> Renderer for Box<R> {
    fn create_surface(
        &mut self,
        window: Arc<dyn NativeWindow>,
        size: PhysicalSize,
    ) -> Result<SurfaceId, RenderError> {
        (**self).create_surface(window, size)
    }

    fn resize_surface(&mut self, id: SurfaceId, size: PhysicalSize) -> Result<(), RenderError> {
        (**self).resize_surface(id, size)
    }

    fn destroy_surface(&mut self, id: SurfaceId) {
        (**self).destroy_surface(id);
    }

    fn create_offscreen(&mut self, size: PhysicalSize) -> Result<OffscreenId, RenderError> {
        (**self).create_offscreen(size)
    }

    fn resize_offscreen(&mut self, id: OffscreenId, size: PhysicalSize) -> Result<(), RenderError> {
        (**self).resize_offscreen(id, size)
    }

    fn readback_rgba(&self, id: OffscreenId) -> Result<RgbaImage, RenderError> {
        (**self).readback_rgba(id)
    }

    fn destroy_offscreen(&mut self, id: OffscreenId) {
        (**self).destroy_offscreen(id);
    }

    fn upload_image(&mut self, id: ImageId, image: &ImageData) -> Result<(), RenderError> {
        (**self).upload_image(id, image)
    }

    fn drop_image(&mut self, id: ImageId) {
        (**self).drop_image(id);
    }

    fn upload_font(&mut self, id: FontId, font: &FontData) -> Result<(), RenderError> {
        (**self).upload_font(id, font)
    }

    fn drop_font(&mut self, id: FontId) {
        (**self).drop_font(id);
    }

    fn render(&mut self, target: RenderTarget, frame: &Frame<'_>) -> Result<(), RenderError> {
        (**self).render(target, frame)
    }

    fn present(&mut self, id: SurfaceId) -> Result<(), RenderError> {
        (**self).present(id)
    }

    fn capabilities(&self) -> Capabilities {
        (**self).capabilities()
    }

    fn trim_idle(&mut self) {
        (**self).trim_idle();
    }
}

/// Headless no-op [`Renderer`] accepting surface/resource lifecycle calls without rasterizing.
///
/// Useful as the fallback renderer when concrete render backend features (such as
/// `render-vello-cpu`) are disabled, or for headless logic/event tests that do not
/// require pixel readback.
#[derive(Clone, Debug)]
pub struct NoopRenderer {
    next_surface: u64,
    next_offscreen: u64,
}

impl NoopRenderer {
    /// Create a new [`NoopRenderer`].
    pub const fn new() -> Self {
        Self {
            next_surface: 1,
            next_offscreen: 1,
        }
    }
}

impl Default for NoopRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer for NoopRenderer {
    fn create_surface(
        &mut self,
        _window: Arc<dyn NativeWindow>,
        _size: PhysicalSize,
    ) -> Result<SurfaceId, RenderError> {
        let id = SurfaceId::new(self.next_surface);
        self.next_surface = self.next_surface.wrapping_add(1).max(1);
        Ok(id)
    }

    fn resize_surface(&mut self, _id: SurfaceId, _size: PhysicalSize) -> Result<(), RenderError> {
        Ok(())
    }

    fn destroy_surface(&mut self, _id: SurfaceId) {}

    fn create_offscreen(&mut self, _size: PhysicalSize) -> Result<OffscreenId, RenderError> {
        let id = OffscreenId::new(self.next_offscreen);
        self.next_offscreen = self.next_offscreen.wrapping_add(1).max(1);
        Ok(id)
    }

    fn resize_offscreen(
        &mut self,
        _id: OffscreenId,
        _size: PhysicalSize,
    ) -> Result<(), RenderError> {
        Ok(())
    }

    fn readback_rgba(&self, _id: OffscreenId) -> Result<RgbaImage, RenderError> {
        Err(RenderError::Unsupported(
            "noop renderer does not support offscreen readback".to_owned(),
        ))
    }

    fn destroy_offscreen(&mut self, _id: OffscreenId) {}

    fn upload_image(&mut self, _id: ImageId, _image: &ImageData) -> Result<(), RenderError> {
        Ok(())
    }

    fn drop_image(&mut self, _id: ImageId) {}

    fn upload_font(&mut self, _id: FontId, _font: &FontData) -> Result<(), RenderError> {
        Ok(())
    }

    fn drop_font(&mut self, _id: FontId) {}

    fn render(&mut self, _target: RenderTarget, _frame: &Frame<'_>) -> Result<(), RenderError> {
        Ok(())
    }

    fn present(&mut self, _id: SurfaceId) -> Result<(), RenderError> {
        Ok(())
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
}

#[cfg(test)]
mod tests {
    use opale_scene::{Color, Rect, Scene};

    use super::*;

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
    fn frame_new_carries_scene_and_multi_damage() {
        let mut scene = Scene::new();
        scene.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::BLACK);
        let rects = [
            Rect::new(0.0, 0.0, 4.0, 4.0),
            Rect::new(6.0, 6.0, 10.0, 10.0),
        ];

        let frame = Frame::new(&scene, Some(&rects), 2.0, Some(Color::WHITE));

        assert_eq!(frame.scene.revision(), scene.revision());
        assert_eq!(frame.scale_factor, 2.0);
        assert_eq!(frame.damage.map(|d| d.len()), Some(2));
    }

    #[test]
    fn renderer_is_object_safe() {
        struct MockRenderer;

        impl Renderer for MockRenderer {
            fn create_surface(
                &mut self,
                _window: Arc<dyn NativeWindow>,
                _size: PhysicalSize,
            ) -> Result<SurfaceId, RenderError> {
                Ok(SurfaceId::new(1))
            }

            fn resize_surface(
                &mut self,
                _id: SurfaceId,
                _size: PhysicalSize,
            ) -> Result<(), RenderError> {
                Ok(())
            }

            fn destroy_surface(&mut self, _id: SurfaceId) {}

            fn create_offscreen(
                &mut self,
                _size: PhysicalSize,
            ) -> Result<OffscreenId, RenderError> {
                Ok(OffscreenId::new(1))
            }

            fn resize_offscreen(
                &mut self,
                _id: OffscreenId,
                _size: PhysicalSize,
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

            fn upload_font(&mut self, _id: FontId, _font: &FontData) -> Result<(), RenderError> {
                Ok(())
            }

            fn drop_font(&mut self, _id: FontId) {}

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

        let mut renderer: Box<dyn Renderer> = Box::new(MockRenderer);
        let font = FontData::new(vec![0, 1, 0, 0], 0).expect("non-empty font bytes");
        renderer
            .upload_font(FontId::new(1), &font)
            .expect("mock font upload should succeed");
        renderer.drop_font(FontId::new(1));
        assert!(!renderer.capabilities().partial_damage);
    }

    #[test]
    fn noop_renderer_allocates_distinct_ids_and_reports_unsupported_readback() {
        let mut noop = NoopRenderer::new();
        let a = noop
            .create_offscreen(PhysicalSize::new(32, 32))
            .expect("noop offscreen creation should succeed");
        let b = noop
            .create_offscreen(PhysicalSize::new(64, 64))
            .expect("noop offscreen creation should succeed");
        assert_ne!(a, b);
        assert!(matches!(
            noop.readback_rgba(a),
            Err(RenderError::Unsupported(_))
        ));

        let mut boxed: Box<dyn Renderer> = Box::new(NoopRenderer::new());
        let c = boxed
            .create_offscreen(PhysicalSize::new(16, 16))
            .expect("boxed Renderer impl should forward cleanly");
        assert!(boxed.resize_offscreen(c, PhysicalSize::new(32, 32)).is_ok());
        boxed.destroy_offscreen(c);
    }
}
