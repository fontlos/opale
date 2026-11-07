//! A renderer surface: pixels, recording context and optional softbuffer target.
//!
//! A surface can be headless (tests) or window-backed (presentation). The
//! softbuffer handle is created lazily when a window is present, and rebuilt
//! on resize.

use std::num::NonZeroU32;
use std::sync::Arc;

use opale_render::{NativeWindow, RenderError, SurfaceSize};
use vello_cpu::{Pixmap, RenderContext, RenderSettings};

use crate::pixel::softbuffer_error;

// vello_cpu 的 Pixmap 尺寸是 u16, 但内部按 tile 向上取整, 直接给 u16::MAX 会溢出.
// 16384 是常见桌面窗口足够大的安全上限, 也远低于 32 位地址空间的分配风险.
pub(crate) const MAX_SURFACE_DIMENSION: u32 = 16_384;

// 把任意 u32 尺寸夹到 vello_cpu 能表示的范围.
fn clamped_size(size: SurfaceSize) -> SurfaceSize {
    SurfaceSize::new(
        size.width.min(MAX_SURFACE_DIMENSION),
        size.height.min(MAX_SURFACE_DIMENSION),
    )
}

// softbuffer 需要持有窗口句柄, 所以渲染器用 Arc 延长窗口生命周期;
// D 和 W 都是同一个窗口类型, 只是 softbuffer 的泛型参数分开.
pub(crate) type WindowHandle = Arc<dyn NativeWindow>;
pub(crate) type SoftbufferSurface = softbuffer::Surface<WindowHandle, WindowHandle>;

// 单个 surface 的资源: 像素缓冲 + 录制/光栅化的上下文 + 可选的窗口提交面.
pub(crate) struct CpuSurface {
    // 已经 clamp 到 u16 的物理尺寸.
    pub(crate) size: SurfaceSize,
    pub(crate) pixmap: Pixmap,
    // 0 尺寸时没有上下文.
    pub(crate) context: Option<RenderContext>,
    // 窗口 surface 才有; headless 单测为 None.
    window: Option<WindowHandle>,
    pub(crate) softbuffer: Option<SoftbufferSurface>,
}

impl CpuSurface {
    // 无窗口 surface: 只做内存光栅化, present 会返回 Unsupported.
    pub(crate) fn new(size: SurfaceSize, settings: RenderSettings) -> Self {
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
    pub(crate) fn with_window(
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
    pub(crate) fn resize(
        &mut self,
        size: SurfaceSize,
        settings: RenderSettings,
    ) -> Result<(), RenderError> {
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
