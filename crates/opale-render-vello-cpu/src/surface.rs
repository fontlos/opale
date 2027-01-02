//! A renderer surface: pixels, recording context and optional softbuffer target.
//!
//! A surface can be headless (tests) or window-backed (presentation). The
//! softbuffer handle is created lazily when a window is present, and rebuilt
//! on resize.

use std::num::NonZeroU32;
use std::sync::Arc;

use opale_render::{NativeWindow, PhysicalSize, RenderError};
use vello_cpu::{Pixmap, RenderContext, RenderSettings};

use crate::pixel::{PhysRect, push_coalesced_phys_rect, softbuffer_error};

// vello_cpu 的 Pixmap 尺寸是 u16, 但内部按 tile 向上取整, 直接给 u16::MAX 会溢出.
// 16384 是常见桌面窗口足够大的安全上限, 也远低于 32 位地址空间的分配风险.
pub(crate) const MAX_SURFACE_DIMENSION: u32 = 16_384;

pub(crate) fn validate_surface_size(size: PhysicalSize) -> Result<(), RenderError> {
    if size.width() > MAX_SURFACE_DIMENSION || size.height() > MAX_SURFACE_DIMENSION {
        return Err(RenderError::InvalidSurfaceSize(size));
    }
    Ok(())
}

// softbuffer 需要持有窗口句柄, 所以渲染器用 Arc 延长窗口生命周期;
// D 和 W 都是同一个窗口类型, 只是 softbuffer 的泛型参数分开.
pub(crate) type WindowHandle = Arc<dyn NativeWindow>;
pub(crate) type SoftbufferSurface = softbuffer::Surface<WindowHandle, WindowHandle>;

// 跟踪自上次 present 以来在 pixmap 上累计的物理脏区, 以便在多缓冲 age == 1 时只拷贝受损像素.
pub(crate) enum PresentDamage {
    Full,
    Partial(Vec<PhysRect>),
}

// 单个 surface 的资源: 像素缓冲 + 录制/光栅化的上下文 + 可选的窗口提交面.
pub(crate) struct CpuSurface {
    pub(crate) size: PhysicalSize,
    pub(crate) pixmap: Pixmap,
    // 0 尺寸时没有上下文 (例如窗口最小化).
    pub(crate) context: Option<RenderContext>,
    // 窗口 surface 才有; headless 单测为 None.
    window: Option<WindowHandle>,
    pub(crate) softbuffer: Option<SoftbufferSurface>,
    pub(crate) pending_present_damage: PresentDamage,
}

impl CpuSurface {
    // 无窗口 surface: 只做内存光栅化, present 会返回 Unsupported.
    pub(crate) fn new(size: PhysicalSize, settings: RenderSettings) -> Result<Self, RenderError> {
        validate_surface_size(size)?;
        let (pixmap, context) = allocate_buffers(size, settings);
        Ok(Self {
            size,
            pixmap,
            context,
            window: None,
            softbuffer: None,
            pending_present_damage: PresentDamage::Full,
        })
    }

    // 有窗口 surface: 同时准备 softbuffer; 0 尺寸先不建, resize 时再补.
    pub(crate) fn with_window(
        window: WindowHandle,
        size: PhysicalSize,
        settings: RenderSettings,
    ) -> Result<Self, RenderError> {
        validate_surface_size(size)?;
        let softbuffer = create_or_resize_softbuffer(None, Some(&window), size)?;
        let (pixmap, context) = allocate_buffers(size, settings);
        Ok(Self {
            size,
            pixmap,
            context,
            window: Some(window),
            softbuffer,
            pending_present_damage: PresentDamage::Full,
        })
    }

    pub(crate) fn record_full_damage(&mut self) {
        self.pending_present_damage = PresentDamage::Full;
    }

    pub(crate) fn record_partial_damage(&mut self, rects: &[PhysRect]) {
        if let PresentDamage::Partial(acc) = &mut self.pending_present_damage {
            for &r in rects {
                push_coalesced_phys_rect(acc, r);
            }
        }
    }

    // 尺寸变化时先同步 softbuffer 再提交 pixmap/context, 保证失败时不与呈现面失步.
    pub(crate) fn resize(
        &mut self,
        size: PhysicalSize,
        settings: RenderSettings,
    ) -> Result<(), RenderError> {
        validate_surface_size(size)?;
        if self.size == size {
            return Ok(());
        }

        let existing = self.softbuffer.take();
        match create_or_resize_softbuffer(existing, self.window.as_ref(), size) {
            Ok(next_softbuffer) => {
                let (pixmap, context) = allocate_buffers(size, settings);
                self.size = size;
                self.pixmap = pixmap;
                self.context = context;
                self.softbuffer = next_softbuffer;
                self.pending_present_damage = PresentDamage::Full;
                Ok(())
            }
            Err(err) => Err(err),
        }
    }
}

fn allocate_buffers(
    size: PhysicalSize,
    settings: RenderSettings,
) -> (Pixmap, Option<RenderContext>) {
    let pixmap = Pixmap::new(size.width() as u16, size.height() as u16);
    let context = if size.is_empty() {
        None
    } else {
        Some(RenderContext::new_with(
            size.width() as u16,
            size.height() as u16,
            settings,
        ))
    };
    (pixmap, context)
}

fn create_or_resize_softbuffer(
    existing: Option<SoftbufferSurface>,
    window: Option<&WindowHandle>,
    size: PhysicalSize,
) -> Result<Option<SoftbufferSurface>, RenderError> {
    let (Some(width), Some(height)) = (
        NonZeroU32::new(size.width()),
        NonZeroU32::new(size.height()),
    ) else {
        return Ok(None);
    };

    if let Some(mut softbuffer) = existing {
        softbuffer.resize(width, height).map_err(softbuffer_error)?;
        return Ok(Some(softbuffer));
    }

    // headless surface: 没有窗口可提交, 保持 None.
    let Some(window) = window else {
        return Ok(None);
    };

    let context = softbuffer::Context::new(Arc::clone(window)).map_err(softbuffer_error)?;
    let mut softbuffer =
        softbuffer::Surface::new(&context, Arc::clone(window)).map_err(softbuffer_error)?;
    softbuffer.resize(width, height).map_err(softbuffer_error)?;
    Ok(Some(softbuffer))
}
