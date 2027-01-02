//! [`CpuRenderer`] implementation backed by `vello_cpu` and `softbuffer`.

// 坐标: 收到的是逻辑坐标的 Scene, 用 Frame::scale_factor 乘到物理像素, RenderContext 与 Pixmap 都是物理尺寸.
// 线程: Renderer 在 UI 线程使用; vello_cpu 内部可以开 worker, 但 trait 本身不要求 Send.

use std::collections::HashMap;
use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;

use opale_render::{
    Capabilities, Frame, OffscreenId, PhysicalSize, RenderError, RenderTarget, Renderer, RgbaImage,
    SurfaceId,
};
use opale_scene::resource::{FontData, FontId, ImageData, ImageId};
use opale_scene::{Affine, Color, Fill};
use vello_cpu::peniko::{Blob, FontData as VelloFontData};
use vello_cpu::{Pixmap, RasterizerSettings, RenderMode, RenderSettings, Resources, TargetInit};

use crate::pixel::{
    build_damage_clip_path, clear_pixmap, clear_pixmap_rects, logical_damage_to_physical,
    pack_pixel, premul_pixmap_from_rgba8, softbuffer_error,
};
use crate::replay::replay_scene;
use crate::surface::{CpuSurface, MAX_SURFACE_DIMENSION, PresentDamage, WindowHandle};

/// A CPU rasterizer implementing the [`Renderer`] contract.
///
/// Supports both native window presentation (`softbuffer`) and headless
/// offscreen pixel readback for deterministic visual tests.
pub struct CpuRenderer {
    // Resources 必须跨帧保留: 图片注册表和 glyph cache 都挂在它上面.
    resources: Resources,
    surfaces: HashMap<SurfaceId, CpuSurface>,
    offscreens: HashMap<OffscreenId, CpuSurface>,
    // 图像在 upload_image 时一次性转为预乘 Pixmap, 绘制期零拷贝引用.
    images: HashMap<ImageId, Arc<Pixmap>>,
    // 字体以零拷贝 Blob 引用共享字节缓冲区, 与 Resources 内的 glyph cache 配合复用.
    fonts: HashMap<FontId, VelloFontData>,
    // 跨帧复用重放图层栈, 避免嵌套 SceneFragment 每节点分配 Vec.
    replay_layer_stack: Vec<bool>,
    next_id: u64,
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
            fonts: HashMap::new(),
            replay_layer_stack: Vec::new(),
            next_id: 1,
            settings,
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    #[cfg(test)]
    pub(crate) fn create_windowless_surface(&mut self, size: PhysicalSize) -> SurfaceId {
        let id = SurfaceId::new(self.alloc_id());
        let surface = CpuSurface::new(size, self.settings).expect("test surface size valid");
        self.surfaces.insert(id, surface);
        id
    }
}

impl Default for CpuRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for CpuRenderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CpuRenderer")
            .field("surfaces", &self.surfaces.len())
            .field("offscreens", &self.offscreens.len())
            .field("images", &self.images.len())
            .field("fonts", &self.fonts.len())
            .finish()
    }
}

impl Renderer for CpuRenderer {
    fn create_surface(
        &mut self,
        window: WindowHandle,
        size: PhysicalSize,
    ) -> Result<SurfaceId, RenderError> {
        let surface = CpuSurface::with_window(window, size, self.settings)?;
        let id = SurfaceId::new(self.alloc_id());
        self.surfaces.insert(id, surface);
        Ok(id)
    }

    fn resize_surface(&mut self, id: SurfaceId, size: PhysicalSize) -> Result<(), RenderError> {
        let surface = self
            .surfaces
            .get_mut(&id)
            .ok_or(RenderError::SurfaceNotFound(id))?;

        surface.resize(size, self.settings)
    }

    fn destroy_surface(&mut self, id: SurfaceId) {
        self.surfaces.remove(&id);
    }

    fn create_offscreen(&mut self, size: PhysicalSize) -> Result<OffscreenId, RenderError> {
        let surface = CpuSurface::new(size, self.settings)?;
        let id = OffscreenId::new(self.alloc_id());
        self.offscreens.insert(id, surface);
        Ok(id)
    }

    fn resize_offscreen(&mut self, id: OffscreenId, size: PhysicalSize) -> Result<(), RenderError> {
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
        let size = PhysicalSize::new(image.width(), image.height());
        if size.is_empty()
            || size.width() > MAX_SURFACE_DIMENSION
            || size.height() > MAX_SURFACE_DIMENSION
        {
            return Err(RenderError::InvalidImageSize(size));
        }

        let pixmap =
            premul_pixmap_from_rgba8(size.width() as u16, size.height() as u16, image.pixels());
        self.images.insert(id, Arc::new(pixmap));
        Ok(())
    }

    fn drop_image(&mut self, id: ImageId) {
        self.images.remove(&id);
    }

    fn upload_font(&mut self, id: FontId, font: &FontData) -> Result<(), RenderError> {
        if !is_valid_sfnt_or_ttc(font.as_slice(), font.index()) {
            return Err(RenderError::InvalidFontData(id));
        }
        // 直接复用 FontData 内部共享字节句柄构造 Blob, 零拷贝.
        let blob = Blob::new(font.shared_bytes());
        self.fonts
            .insert(id, VelloFontData::new(blob, font.index()));
        Ok(())
    }

    fn drop_font(&mut self, id: FontId) {
        self.fonts.remove(&id);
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

        let clear_color = frame.clear.unwrap_or(Color::TRANSPARENT);
        let safe_scale = if frame.scale_factor.is_finite() && frame.scale_factor > 0.0 {
            frame.scale_factor
        } else {
            1.0
        };

        let phys_damage = frame.damage.map(|rects| {
            logical_damage_to_physical(
                rects,
                safe_scale,
                surface.pixmap.width(),
                surface.pixmap.height(),
            )
        });

        // 显式空脏区切片 (或裁切后为空): 不清屏也不重光栅化, 原样保留目标像素.
        if let Some(rects) = &phys_damage
            && rects.is_empty()
        {
            return Ok(());
        }

        context.reset();
        let damage_bounds = if let Some(rects) = &phys_damage {
            // 受损像素先清为透明黑, 再在整数对齐的 clip_layer 内绘制 clear_color 与场景:
            // 这样场景直接混合到 clear_color 上, pop_layer 再覆盖到透明黑上, 与全帧光栅化逐 bit 完全等价,
            // 同时 clip 外部的未受损像素保持零改动.
            clear_pixmap_rects(&mut surface.pixmap, rects, Color::TRANSPARENT);
            let (clip_path, bounds) = build_damage_clip_path(rects);
            context.set_transform(Affine::IDENTITY);
            context.set_fill_rule(Fill::NonZero);
            context.push_clip_layer(&clip_path);
            if clear_color != Color::TRANSPARENT {
                context.set_paint(clear_color);
                for r in rects {
                    context.fill_rect(&r.to_rect());
                }
            }
            Some(bounds)
        } else {
            clear_pixmap(&mut surface.pixmap, clear_color);
            None
        };

        replay_scene(
            context,
            &mut self.resources,
            &self.images,
            &self.fonts,
            frame.scene,
            safe_scale,
            damage_bounds,
            &mut self.replay_layer_stack,
        );

        if damage_bounds.is_some() {
            context.pop_layer();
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

        if let Some(rects) = &phys_damage {
            surface.record_partial_damage(rects);
        } else {
            surface.record_full_damage();
        }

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

        // 当且仅当 OS 后备缓冲保留了上一帧内容 (age == 1) 且仅记录了局部脏区时,
        // 只打包受损像素行并走 present_with_damage; 否则整帧拷贝保留的权威 Pixmap, 杜绝多缓冲残影.
        let result = match (&surface.pending_present_damage, buffer.age()) {
            (PresentDamage::Partial(rects), 1) => {
                let stride = usize::from(surface.pixmap.width());
                let mut sb_rects = Vec::with_capacity(rects.len());
                for r in rects {
                    let x0 = usize::from(r.x0);
                    let x1 = usize::from(r.x1);
                    for y in usize::from(r.y0)..usize::from(r.y1) {
                        let row = y * stride;
                        for x in x0..x1 {
                            buffer[row + x] = pack_pixel(pixels[row + x]);
                        }
                    }
                    if let (Some(w), Some(h)) = (
                        NonZeroU32::new(u32::from(r.x1 - r.x0)),
                        NonZeroU32::new(u32::from(r.y1 - r.y0)),
                    ) {
                        sb_rects.push(softbuffer::Rect {
                            x: u32::from(r.x0),
                            y: u32::from(r.y0),
                            width: w,
                            height: h,
                        });
                    }
                }
                buffer
                    .present_with_damage(&sb_rects)
                    .map_err(softbuffer_error)
            }
            _ => {
                // softbuffer 是 0RGB; vello 的预乘 alpha 在这里丢弃, 因为窗口是不透明的.
                for (dst, src) in buffer.iter_mut().zip(pixels) {
                    *dst = pack_pixel(*src);
                }
                buffer.present().map_err(softbuffer_error)
            }
        };

        if result.is_ok() {
            surface.pending_present_damage = PresentDamage::Partial(Vec::new());
        }
        result
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            partial_damage: true,
            offscreen_readback: true,
            hardware_accelerated: false,
            transparent_surface: false,
            max_surface_size: Some(PhysicalSize::new(
                MAX_SURFACE_DIMENSION,
                MAX_SURFACE_DIMENSION,
            )),
        }
    }

    fn trim_idle(&mut self) {
        self.replay_layer_stack.clear();
        if self.replay_layer_stack.capacity() > 64 {
            self.replay_layer_stack.shrink_to_fit();
        }
        // 重置各表面录制上下文以释放上帧路径/条带缓冲, 保留 Pixmap 像素以供随时 present 或 readback.
        for surface in self
            .surfaces
            .values_mut()
            .chain(self.offscreens.values_mut())
        {
            if let Some(ctx) = surface.context.as_mut() {
                ctx.reset();
            }
        }
        if self.surfaces.capacity() > self.surfaces.len().saturating_mul(2).max(8) {
            self.surfaces.shrink_to_fit();
        }
        if self.offscreens.capacity() > self.offscreens.len().saturating_mul(2).max(8) {
            self.offscreens.shrink_to_fit();
        }
        if self.images.capacity() > self.images.len().saturating_mul(2).max(16) {
            self.images.shrink_to_fit();
        }
        if self.fonts.capacity() > self.fonts.len().saturating_mul(2).max(16) {
            self.fonts.shrink_to_fit();
        }
    }
}

// 校验最小 OpenType/TrueType 单字体或 TTC/OTC 集合头与字面索引边界, 尽早拦截损坏载荷.
fn is_valid_sfnt_or_ttc(bytes: &[u8], index: u32) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    let tag = [bytes[0], bytes[1], bytes[2], bytes[3]];
    match &tag {
        b"ttcf" => {
            let num_fonts = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
            index < num_fonts
        }
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"true" | b"typ1" => index == 0,
        _ => false,
    }
}
