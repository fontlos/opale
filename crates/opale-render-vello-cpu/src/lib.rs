//! A CPU renderer backed by `vello_cpu`.

// 这个 crate 是 `Renderer` 契约的第一个实现: 用 vello_cpu 在内存里光栅化, 不依赖 GPU.
// 目前只完成渲染核心; 把 Pixmap 提交到窗口的 softbuffer 适配会在依赖可用后补上, 所以 present 暂时返回 Unsupported.
// 坐标: 收到的是逻辑坐标的 Scene, 用 Frame::scale_factor 乘到物理像素, RenderContext 与 Pixmap 都是物理尺寸.
// 线程: Renderer 在 UI 线程使用; vello_cpu 内部可以开 worker, 但 trait 本身不要求 Send.

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::Arc;

use opale_render::{
    Capabilities, Frame, NativeWindow, RenderError, Renderer, SurfaceId, SurfaceSize,
};
use opale_scene::{Affine, Brush, Color, Op};
use vello_cpu::color::PremulRgba8;
use vello_cpu::{
    Pixmap, RasterizerSettings, RenderContext, RenderMode, RenderSettings, Resources, TargetInit,
};

// vello_cpu 的 Pixmap 尺寸是 u16, 但内部按 tile 向上取整, 直接给 u16::MAX 会溢出.
// 16384 是常见桌面窗口足够大的安全上限, 也远低于 32 位地址空间的分配风险.
const MAX_SURFACE_DIMENSION: u32 = 16_384;

// softbuffer 需要持有窗口句柄, 所以渲染器用 Arc 延长窗口生命周期;
// D 和 W 都是同一个窗口类型, 只是 softbuffer 的泛型参数分开.
type WindowHandle = Arc<dyn NativeWindow>;
type SoftbufferSurface = softbuffer::Surface<WindowHandle, WindowHandle>;

/// A CPU rasterizer implementing the [`Renderer`] contract.
///
/// Rendering is fully headless for now: frames are rasterized into an internal
/// [`Pixmap`], while [`Renderer::present`] reports [`RenderError::Unsupported`]
/// until a window presentation backend is added.
pub struct CpuRenderer {
    // Resources 必须跨帧保留: 图片注册表和 glyph cache 都挂在它上面.
    resources: Resources,
    // 每个 surface 自己拥有 Pixmap 和 RenderContext, 互不干扰.
    surfaces: HashMap<SurfaceId, CpuSurface>,
    // 下一个 surface id; 只增不减, 销毁后也不复用.
    next_surface_id: u64,
    // RenderContext 的创建参数, resize 时复用.
    settings: RenderSettings,
}

impl CpuRenderer {
    /// Create a CPU renderer with detected SIMD level and default thread count.
    pub fn new() -> Self {
        Self::with_settings(RenderSettings::default())
    }

    /// Create a CPU renderer with explicit vello_cpu settings.
    pub fn with_settings(settings: RenderSettings) -> Self {
        Self {
            resources: Resources::new(),
            surfaces: HashMap::new(),
            next_surface_id: 1,
            settings,
        }
    }

    // 创建 surface 的内部实现; 测试没有窗口, 直接走这里.
    #[cfg(test)]
    fn create_surface_inner(&mut self, size: SurfaceSize) -> SurfaceId {
        let id = SurfaceId::new(self.next_surface_id);
        self.next_surface_id += 1;
        self.surfaces
            .insert(id, CpuSurface::new(size, self.settings));
        id
    }

    // 只给单元测试读回像素, 不暴露到公开 API.
    #[cfg(test)]
    fn surface_pixmap(&self, id: SurfaceId) -> Option<&Pixmap> {
        self.surfaces.get(&id).map(|surface| &surface.pixmap)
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

    fn resize(&mut self, id: SurfaceId, size: SurfaceSize) -> Result<(), RenderError> {
        let surface = self
            .surfaces
            .get_mut(&id)
            .ok_or(RenderError::SurfaceNotFound(id))?;

        surface.resize(size, self.settings)
    }

    fn render(&mut self, id: SurfaceId, frame: &Frame<'_>) -> Result<(), RenderError> {
        let surface = self
            .surfaces
            .get_mut(&id)
            .ok_or(RenderError::SurfaceNotFound(id))?;

        // 空 surface 没有可写的像素, 直接成功结束.
        let Some(context) = surface.context.as_mut() else {
            return Ok(());
        };

        // 先清屏再重放; 清屏自己完成, 所以 RasterizerSettings 用 SrcOver.
        // 这样即使 Scene 为空, 也能保证 clear 颜色落到整张 Pixmap.
        if let Some(color) = frame.clear {
            clear_pixmap(&mut surface.pixmap, color);
        }

        context.reset();
        let scale = Affine::scale(frame.scale_factor);

        for op in frame.scene.ops() {
            match op {
                Op::FillRect {
                    rect,
                    brush,
                    transform,
                } => {
                    set_brush(context, brush);
                    context.set_transform(scale * *transform);
                    context.fill_rect(rect);
                }
                Op::FillPath {
                    path,
                    brush,
                    transform,
                } => {
                    set_brush(context, brush);
                    context.set_transform(scale * *transform);
                    context.fill_path(path);
                }
                Op::StrokePath {
                    path,
                    stroke,
                    brush,
                    transform,
                } => {
                    set_brush(context, brush);
                    context.set_stroke(stroke.clone());
                    context.set_transform(scale * *transform);
                    context.stroke_path(path);
                }
                Op::PushClip { rect, transform } => {
                    context.set_transform(scale * *transform);
                    context.push_clip_rect(rect);
                }
                Op::PopClip => context.pop_clip(),
                // non_exhaustive: 新 op 由后端按需支持, 未知 op 先忽略.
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

        // 没有窗口的 headless surface (单测) 或 0 尺寸时无法提交.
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

    fn destroy_surface(&mut self, id: SurfaceId) {
        self.surfaces.remove(&id);
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            // 0.4 还不做 damage, 总是全量光栅化.
            damage: false,
            max_surface_size: Some(SurfaceSize::new(
                MAX_SURFACE_DIMENSION,
                MAX_SURFACE_DIMENSION,
            )),
        }
    }
}

// 单个 surface 的资源: 像素缓冲 + 录制/光栅化的上下文 + 可选的窗口提交面.
struct CpuSurface {
    // 已经 clamp 到 u16 的物理尺寸.
    size: SurfaceSize,
    pixmap: Pixmap,
    // 0 尺寸时没有上下文.
    context: Option<RenderContext>,
    // 窗口 surface 才有; headless 单测为 None.
    window: Option<WindowHandle>,
    softbuffer: Option<SoftbufferSurface>,
}

impl CpuSurface {
    // 无窗口 surface: 只做内存光栅化, present 会返回 Unsupported.
    fn new(size: SurfaceSize, settings: RenderSettings) -> Self {
        let size = clamped_size(size);
        let pixmap = Pixmap::new(size.width as u16, size.height as u16);
        let context = if size.is_empty() {
            None
        } else {
            Some(RenderContext::new_with(
                size.width as u16,
                size.height as u16,
                settings,
            ))
        };

        Self {
            size,
            pixmap,
            context,
            window: None,
            softbuffer: None,
        }
    }

    // 有窗口 surface: 同时准备 softbuffer; 0 尺寸先不建, resize 时再补.
    fn with_window(
        window: WindowHandle,
        size: SurfaceSize,
        settings: RenderSettings,
    ) -> Result<Self, RenderError> {
        let mut surface = Self::new(size, settings);
        surface.window = Some(window);
        surface.sync_softbuffer()?;
        Ok(surface)
    }

    // 尺寸变化时重建像素缓冲, 并同步 softbuffer.
    fn resize(&mut self, size: SurfaceSize, settings: RenderSettings) -> Result<(), RenderError> {
        let size = clamped_size(size);
        if self.size == size {
            return Ok(());
        }

        self.size = size;
        self.pixmap = Pixmap::new(size.width as u16, size.height as u16);
        self.context = if size.is_empty() {
            None
        } else {
            Some(RenderContext::new_with(
                size.width as u16,
                size.height as u16,
                settings,
            ))
        };

        self.sync_softbuffer()
    }

    // 把 softbuffer 调整到当前尺寸; 首次调用时创建上下文和窗口 surface.
    fn sync_softbuffer(&mut self) -> Result<(), RenderError> {
        if self.size.is_empty() {
            self.softbuffer = None;
            return Ok(());
        }

        let width =
            NonZeroU32::new(self.size.width).ok_or(RenderError::InvalidSurfaceSize(self.size))?;
        let height =
            NonZeroU32::new(self.size.height).ok_or(RenderError::InvalidSurfaceSize(self.size))?;

        if let Some(softbuffer) = self.softbuffer.as_mut() {
            return softbuffer.resize(width, height).map_err(softbuffer_error);
        }

        // headless surface: 没有窗口可提交, 保持 None.
        let Some(window) = self.window.clone() else {
            return Ok(());
        };

        let context = softbuffer::Context::new(window.clone()).map_err(softbuffer_error)?;
        let mut softbuffer =
            softbuffer::Surface::new(&context, window).map_err(softbuffer_error)?;
        softbuffer.resize(width, height).map_err(softbuffer_error)?;
        self.softbuffer = Some(softbuffer);
        Ok(())
    }
}

// 把任意 u32 尺寸夹到 vello_cpu 能表示的范围.
fn clamped_size(size: SurfaceSize) -> SurfaceSize {
    SurfaceSize::new(
        size.width.min(MAX_SURFACE_DIMENSION),
        size.height.min(MAX_SURFACE_DIMENSION),
    )
}

// 清屏颜色是 sRGB, Pixmap 存的是预乘 RGBA8.
fn clear_pixmap(pixmap: &mut Pixmap, color: Color) {
    let pixel = color.premultiply().to_rgba8();
    pixmap.data_mut().fill(pixel);
}

// softbuffer 的错误带原始窗口指针, 不满足 RenderError 的 Send + Sync 要求;
// 转成字符串保留信息, 同时让错误能跨线程传递.
fn softbuffer_error(error: softbuffer::SoftBufferError) -> RenderError {
    RenderError::backend(std::io::Error::other(format!("softbuffer: {error}")))
}

// softbuffer 要 0RGB, 最高 8 位必须为 0; alpha 直接丢弃.
fn pack_pixel(pixel: PremulRgba8) -> u32 {
    (u32::from(pixel.r) << 16) | (u32::from(pixel.g) << 8) | u32::from(pixel.b)
}

// 0.4 只支持纯色; 渐变/图片需要注册到 Resources, 留到后续阶段.
fn set_brush(context: &mut RenderContext, brush: &Brush) {
    match brush {
        Brush::Solid(color) => context.set_paint(*color),
        // TODO: 渐变和图片画刷还没有接入, 先用透明避免错误地复用上一次 paint.
        _ => context.set_paint(Color::TRANSPARENT),
    }
}

#[cfg(test)]
mod tests {
    // 测试失败就应该 panic, 允许 unwrap/expect 让断言保持直白.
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

    fn expected(color: Color) -> vello_cpu::color::PremulRgba8 {
        color.premultiply().to_rgba8()
    }

    #[test]
    fn clear_fills_the_whole_pixmap() {
        let mut renderer = test_renderer();
        let id = renderer.create_surface_inner(SurfaceSize::new(100, 100));
        let scene = Scene::new();
        let frame = Frame::new(&scene, None, 1.0, Some(red()));

        renderer.render(id, &frame).unwrap();

        let pixmap = renderer.surface_pixmap(id).unwrap();
        assert_eq!(pixmap.width(), 100);
        assert_eq!(pixmap.height(), 100);
        assert!(pixmap.data().iter().all(|pixel| *pixel == expected(red())));
    }

    #[test]
    fn transparent_clear_zeroes_the_pixmap() {
        let mut renderer = test_renderer();
        let id = renderer.create_surface_inner(SurfaceSize::new(4, 3));
        let scene = Scene::new();
        let frame = Frame::new(&scene, None, 1.0, Some(Color::TRANSPARENT));

        renderer.render(id, &frame).unwrap();

        let pixmap = renderer.surface_pixmap(id).unwrap();
        assert!(
            pixmap
                .data()
                .iter()
                .all(|pixel| *pixel == expected(Color::TRANSPARENT))
        );
    }

    #[test]
    fn resize_reallocates_the_pixmap() {
        let mut renderer = test_renderer();
        let id = renderer.create_surface_inner(SurfaceSize::new(10, 10));

        renderer.resize(id, SurfaceSize::new(20, 30)).unwrap();

        let pixmap = renderer.surface_pixmap(id).unwrap();
        assert_eq!(pixmap.width(), 20);
        assert_eq!(pixmap.height(), 30);
    }

    #[test]
    fn oversized_surface_is_clamped() {
        let mut renderer = test_renderer();
        let id = renderer.create_surface_inner(SurfaceSize::new(u32::MAX, 1));

        let pixmap = renderer.surface_pixmap(id).unwrap();
        assert_eq!(pixmap.width(), MAX_SURFACE_DIMENSION as u16);
        assert_eq!(pixmap.height(), 1);
    }

    #[test]
    fn fill_rect_is_scaled_by_frame_scale_factor() {
        let mut renderer = test_renderer();
        let id = renderer.create_surface_inner(SurfaceSize::new(20, 20));
        let mut scene = Scene::new();
        scene.fill_rect(opale_scene::Rect::new(0.0, 0.0, 10.0, 10.0), red());
        let frame = Frame::new(&scene, None, 2.0, Some(Color::TRANSPARENT));

        renderer.render(id, &frame).unwrap();

        let pixmap = renderer.surface_pixmap(id).unwrap();
        // 逻辑 10x10 在 2x 下覆盖整个 20x20 物理像素.
        assert!(pixmap.data().iter().all(|pixel| *pixel == expected(red())));
    }

    #[test]
    fn pixel_pack_is_0rgb() {
        assert_eq!(pack_pixel(expected(red())), 0x00FF_0000);
        assert_eq!(pack_pixel(expected(Color::BLACK)), 0);
    }

    #[test]
    fn present_reports_missing_softbuffer() {
        let mut renderer = test_renderer();
        let id = renderer.create_surface_inner(SurfaceSize::new(1, 1));

        let error = renderer.present(id).unwrap_err();
        assert!(matches!(error, RenderError::Unsupported(_)));
    }

    #[test]
    fn unknown_surface_is_reported() {
        let mut renderer = test_renderer();

        let error = renderer
            .resize(SurfaceId::new(999), SurfaceSize::new(1, 1))
            .unwrap_err();
        assert!(matches!(error, RenderError::SurfaceNotFound(_)));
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
