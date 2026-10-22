//! A CPU renderer backed by `vello_cpu` and `softbuffer`.

// 坐标: 收到的是逻辑坐标的 Scene, 用 Frame::scale_factor 乘到物理像素, RenderContext 与 Pixmap 都是物理尺寸.
// 线程: Renderer 在 UI 线程使用; vello_cpu 内部可以开 worker, 但 trait 本身不要求 Send.

mod pixel;
mod surface;

use std::collections::HashMap;

use opale_render::{
    Capabilities, Frame, OffscreenId, RenderError, RenderTarget, Renderer, RgbaImage, SurfaceId,
    SurfaceSize,
};
use opale_scene::{Affine, Brush, ClipShape, Color, DrawOp, ImageData, ImageId};
use vello_cpu::kurbo::Shape;
use vello_cpu::{
    RasterizerSettings, RenderContext, RenderMode, RenderSettings, Resources, TargetInit,
};

use crate::pixel::{clear_pixmap, pack_pixel, softbuffer_error};
use crate::surface::{CpuSurface, WindowHandle};

// vello_cpu 的 Pixmap 尺寸是 u16, 但内部按 tile 向上取整, 直接给 u16::MAX 会溢出.
// 16384 是常见桌面窗口足够大的安全上限, 也远低于 32 位地址空间的分配风险.
const MAX_SURFACE_DIMENSION: u32 = 16_384;

/// A CPU rasterizer implementing the [`Renderer`] contract.
///
/// Supports both native window presentation (`softbuffer`) and headless
/// offscreen pixel readback for deterministic visual tests.
pub struct CpuRenderer {
    // Resources 必须跨帧保留: 图片注册表和 glyph cache 都挂在它上面.
    resources: Resources,
    surfaces: HashMap<SurfaceId, CpuSurface>,
    offscreens: HashMap<OffscreenId, CpuSurface>,
    // 暂存已上传图像数据, Batch 4b 接入 DrawImage 光栅化时直接消费.
    images: HashMap<ImageId, ImageData>,
    next_surface_id: u64,
    next_offscreen_id: u64,
    settings: RenderSettings,
}

impl CpuRenderer {
    /// Create a CPU renderer with detected SIMD level and default thread count.
    pub fn new() -> Self {
        Self::with_settings(RenderSettings::default())
    }

    /// Create a CPU renderer with explicit `vello_cpu` settings.
    pub fn with_settings(settings: RenderSettings) -> Self {
        Self {
            resources: Resources::new(),
            surfaces: HashMap::new(),
            offscreens: HashMap::new(),
            images: HashMap::new(),
            next_surface_id: 1,
            next_offscreen_id: 1,
            settings,
        }
    }

    #[cfg(test)]
    fn create_windowless_surface(&mut self, size: SurfaceSize) -> SurfaceId {
        let id = SurfaceId::new(self.next_surface_id);
        self.next_surface_id += 1;
        self.surfaces
            .insert(id, CpuSurface::new(size, self.settings));
        id
    }
}

impl Default for CpuRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer for CpuRenderer {
    fn create_surface(
        &mut self,
        window: WindowHandle,
        size: SurfaceSize,
    ) -> Result<SurfaceId, RenderError> {
        let surface = CpuSurface::with_window(window, size, self.settings)?;
        let id = SurfaceId::new(self.next_surface_id);
        self.next_surface_id += 1;
        self.surfaces.insert(id, surface);
        Ok(id)
    }

    fn resize_surface(&mut self, id: SurfaceId, size: SurfaceSize) -> Result<(), RenderError> {
        let surface = self
            .surfaces
            .get_mut(&id)
            .ok_or(RenderError::SurfaceNotFound(id))?;

        surface.resize(size, self.settings)
    }

    fn destroy_surface(&mut self, id: SurfaceId) {
        self.surfaces.remove(&id);
    }

    fn create_offscreen(&mut self, size: SurfaceSize) -> Result<OffscreenId, RenderError> {
        let id = OffscreenId::new(self.next_offscreen_id);
        self.next_offscreen_id += 1;
        self.offscreens
            .insert(id, CpuSurface::new(size, self.settings));
        Ok(id)
    }

    fn resize_offscreen(&mut self, id: OffscreenId, size: SurfaceSize) -> Result<(), RenderError> {
        let target = self
            .offscreens
            .get_mut(&id)
            .ok_or(RenderError::OffscreenNotFound(id))?;

        target.resize(size, self.settings)
    }

    fn readback_rgba(&self, id: OffscreenId) -> Result<RgbaImage, RenderError> {
        let target = self
            .offscreens
            .get(&id)
            .ok_or(RenderError::OffscreenNotFound(id))?;

        let width = u32::from(target.pixmap.width());
        let height = u32::from(target.pixmap.height());
        let mut bytes = Vec::with_capacity(target.pixmap.data().len() * 4);
        for pixel in target.pixmap.data() {
            bytes.extend_from_slice(&[pixel.r, pixel.g, pixel.b, pixel.a]);
        }

        RgbaImage::new(width, height, bytes).ok_or_else(|| {
            RenderError::backend(std::io::Error::other("pixmap dimensions overflow"))
        })
    }

    fn destroy_offscreen(&mut self, id: OffscreenId) {
        self.offscreens.remove(&id);
    }

    fn upload_image(&mut self, id: ImageId, image: &ImageData) -> Result<(), RenderError> {
        self.images.insert(id, image.clone());
        Ok(())
    }

    fn drop_image(&mut self, id: ImageId) {
        self.images.remove(&id);
    }

    fn render(&mut self, target: RenderTarget, frame: &Frame<'_>) -> Result<(), RenderError> {
        let surface = match target {
            RenderTarget::Window(id) => self
                .surfaces
                .get_mut(&id)
                .ok_or(RenderError::SurfaceNotFound(id))?,
            RenderTarget::Offscreen(id) => self
                .offscreens
                .get_mut(&id)
                .ok_or(RenderError::OffscreenNotFound(id))?,
        };

        // 空目标没有可写像素, 直接成功结束.
        let Some(context) = surface.context.as_mut() else {
            return Ok(());
        };

        // 先清屏再重放; 清屏自己完成, 所以 RasterizerSettings 用 SrcOver.
        if let Some(color) = frame.clear {
            clear_pixmap(&mut surface.pixmap, color);
        }

        context.reset();
        let scale = Affine::scale(frame.scale_factor);

        for op in frame.scene.ops() {
            match op {
                DrawOp::FillRect {
                    rect,
                    brush,
                    transform,
                } => {
                    set_brush(context, brush);
                    context.set_transform(scale * *transform);
                    context.fill_rect(rect);
                }
                DrawOp::FillRoundedRect {
                    rrect,
                    brush,
                    transform,
                } => {
                    set_brush(context, brush);
                    context.set_transform(scale * *transform);
                    context.fill_path(&rrect.to_path(0.1));
                }
                DrawOp::FillPath {
                    path,
                    brush,
                    transform,
                    ..
                } => {
                    if let Some(bez_path) = frame.scene.path(*path) {
                        set_brush(context, brush);
                        context.set_transform(scale * *transform);
                        context.fill_path(bez_path);
                    }
                }
                DrawOp::StrokePath {
                    path,
                    stroke,
                    brush,
                    transform,
                } => {
                    if let Some(bez_path) = frame.scene.path(*path) {
                        set_brush(context, brush);
                        context.set_stroke(stroke.clone());
                        context.set_transform(scale * *transform);
                        context.stroke_path(bez_path);
                    }
                }
                DrawOp::PushLayer { layer, transform } => {
                    // TODO(Batch 4b): 完整接入 vello_cpu 的透明度, 混合模式与圆角/路径裁切图层.
                    context.set_transform(scale * *transform);
                    if let ClipShape::Rect(rect) = layer.clip {
                        context.push_clip_rect(&rect);
                    }
                }
                DrawOp::PopLayer => context.pop_clip(),
                // non_exhaustive: 其余新原语将在 Batch 4b 完整实现.
                _ => {}
            }
        }

        // 多线程 dispatcher 必须在 rasterize 前 flush.
        context.flush();

        let settings = RasterizerSettings {
            render_mode: RenderMode::OptimizeSpeed,
            target_init: TargetInit::SrcOver,
            pixel_format: vello_cpu::PixelFormat::Rgba8,
            offset: (0, 0),
        };
        context.render_with(&mut surface.pixmap, &mut self.resources, settings);

        Ok(())
    }

    fn present(&mut self, id: SurfaceId) -> Result<(), RenderError> {
        let surface = self
            .surfaces
            .get_mut(&id)
            .ok_or(RenderError::SurfaceNotFound(id))?;

        let Some(softbuffer) = surface.softbuffer.as_mut() else {
            return Err(RenderError::Unsupported(
                "softbuffer surface is not available".to_owned(),
            ));
        };

        let mut buffer = softbuffer.buffer_mut().map_err(softbuffer_error)?;
        let pixels = surface.pixmap.data();
        if buffer.len() != pixels.len() {
            return Err(RenderError::backend(std::io::Error::other(format!(
                "softbuffer buffer has {} pixels, pixmap has {}",
                buffer.len(),
                pixels.len()
            ))));
        }

        // softbuffer 是 0RGB; vello 的预乘 alpha 在这里丢弃, 因为窗口是不透明的.
        for (dst, src) in buffer.iter_mut().zip(pixels) {
            *dst = pack_pixel(*src);
        }

        buffer.present().map_err(softbuffer_error)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            partial_damage: false,
            offscreen_readback: true,
            hardware_accelerated: false,
            max_surface_size: Some(SurfaceSize::new(
                MAX_SURFACE_DIMENSION,
                MAX_SURFACE_DIMENSION,
            )),
        }
    }
}

// 把任意 u32 尺寸夹到 vello_cpu 能表示的范围.
fn clamped_size(size: SurfaceSize) -> SurfaceSize {
    SurfaceSize::new(
        size.width.min(MAX_SURFACE_DIMENSION),
        size.height.min(MAX_SURFACE_DIMENSION),
    )
}

fn set_brush(context: &mut RenderContext, brush: &Brush) {
    match brush {
        Brush::Solid(color) => context.set_paint(*color),
        // TODO(Batch 4b): 渐变和图片画刷接入前先用透明避免误复用上次 paint.
        _ => context.set_paint(Color::TRANSPARENT),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use opale_scene::Scene;
    use vello_cpu::Level;

    // 测试固定用 fallback + 单线程, 保证像素结果确定.
    fn test_renderer() -> CpuRenderer {
        CpuRenderer::with_settings(RenderSettings {
            level: Level::baseline(),
            num_threads: 0,
        })
    }

    fn red() -> Color {
        Color::from_rgb8(255, 0, 0)
    }

    fn expected_rgba(color: Color) -> [u8; 4] {
        let p = color.premultiply().to_rgba8();
        [p.r, p.g, p.b, p.a]
    }

    #[test]
    fn offscreen_clear_fills_the_whole_target() {
        let mut renderer = test_renderer();
        let id = renderer.create_offscreen(SurfaceSize::new(32, 24)).unwrap();
        let scene = Scene::new();
        let frame = Frame::new(&scene, None, 1.0, Some(red()));

        renderer
            .render(RenderTarget::Offscreen(id), &frame)
            .unwrap();

        let image = renderer.readback_rgba(id).unwrap();
        assert_eq!(image.width(), 32);
        assert_eq!(image.height(), 24);
        assert!(
            image
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|&px| px == expected_rgba(red()))
        );
    }

    #[test]
    fn transparent_clear_zeroes_offscreen_target() {
        let mut renderer = test_renderer();
        let id = renderer.create_offscreen(SurfaceSize::new(4, 3)).unwrap();
        let scene = Scene::new();
        let frame = Frame::new(&scene, None, 1.0, Some(Color::TRANSPARENT));

        renderer
            .render(RenderTarget::Offscreen(id), &frame)
            .unwrap();

        let image = renderer.readback_rgba(id).unwrap();
        assert!(image.pixels().iter().all(|&b| b == 0));
    }

    #[test]
    fn resize_offscreen_reallocates_target() {
        let mut renderer = test_renderer();
        let id = renderer.create_offscreen(SurfaceSize::new(10, 10)).unwrap();

        renderer
            .resize_offscreen(id, SurfaceSize::new(20, 30))
            .unwrap();

        let image = renderer.readback_rgba(id).unwrap();
        assert_eq!(image.width(), 20);
        assert_eq!(image.height(), 30);
    }

    #[test]
    fn oversized_offscreen_is_clamped() {
        let mut renderer = test_renderer();
        let id = renderer
            .create_offscreen(SurfaceSize::new(u32::MAX, 1))
            .unwrap();

        let image = renderer.readback_rgba(id).unwrap();
        assert_eq!(image.width(), MAX_SURFACE_DIMENSION);
        assert_eq!(image.height(), 1);
    }

    #[test]
    fn fill_rect_is_scaled_by_frame_scale_factor() {
        let mut renderer = test_renderer();
        let id = renderer.create_offscreen(SurfaceSize::new(20, 20)).unwrap();
        let mut scene = Scene::new();
        scene.fill_rect(opale_scene::Rect::new(0.0, 0.0, 10.0, 10.0), red());
        let frame = Frame::new(&scene, None, 2.0, Some(Color::TRANSPARENT));

        renderer
            .render(RenderTarget::Offscreen(id), &frame)
            .unwrap();

        let image = renderer.readback_rgba(id).unwrap();
        assert!(
            image
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|&px| px == expected_rgba(red()))
        );
    }

    #[test]
    fn pixel_pack_is_0rgb() {
        assert_eq!(pack_pixel(red().premultiply().to_rgba8()), 0x00FF_0000);
        assert_eq!(pack_pixel(Color::BLACK.premultiply().to_rgba8()), 0);
    }

    #[test]
    fn present_reports_missing_softbuffer() {
        let mut renderer = test_renderer();
        let id = renderer.create_windowless_surface(SurfaceSize::new(1, 1));

        let error = renderer.present(id).unwrap_err();
        assert!(matches!(error, RenderError::Unsupported(_)));
    }

    #[test]
    fn unknown_targets_are_reported() {
        let mut renderer = test_renderer();

        assert!(matches!(
            renderer.resize_surface(SurfaceId::new(999), SurfaceSize::new(1, 1)),
            Err(RenderError::SurfaceNotFound(_))
        ));
        assert!(matches!(
            renderer.readback_rgba(OffscreenId::new(999)),
            Err(RenderError::OffscreenNotFound(_))
        ));
    }

    #[test]
    fn upload_and_drop_image_succeed() {
        let mut renderer = test_renderer();
        let img = ImageData::new(2, 2, vec![255; 16]).unwrap();
        let id = ImageId::new(1);

        renderer.upload_image(id, &img).unwrap();
        assert!(renderer.images.contains_key(&id));
        renderer.drop_image(id);
        assert!(!renderer.images.contains_key(&id));
    }

    #[test]
    fn render_error_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<RenderError>();
    }

    #[test]
    fn renderer_error_source_is_preserved() {
        let error = RenderError::backend(std::io::Error::other("boom"));
        assert!(std::error::Error::source(&error).is_some());
    }
}
