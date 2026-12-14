//! Object-safe [`Renderer`] backend trait and contract unit tests.

use std::sync::Arc;

use opale_platform::NativeWindow;
use opale_scene::resource::{FontData, FontId, ImageData, ImageId};

use crate::{
    Capabilities, Frame, OffscreenId, RenderError, RenderTarget, RgbaImage, SurfaceId, SurfaceSize,
};

/// An object-safe rendering backend contract.
///
/// The engine owns [`Scene`](opale_scene::Scene) recording while the
/// composition root coordinates target lifecycles, resource uploads,
/// [`render`](Renderer::render), and [`present`](Renderer::present).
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
}

#[cfg(test)]
mod tests {
    use opale_scene::{Color, Rect, Scene};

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
}
