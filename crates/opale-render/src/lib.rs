//! Renderer contract for Opale.
//!
//! A renderer consumes a [`Scene`] list and presents it into a native window surface.
//! Backends (CPU, GPU, ...) implement [`Renderer`]

// 这里只定义 `Renderer` trait 供 core 依赖, 本身不依赖任何具体后端

// 一次 surface 的典型生命周期: create_surface -> resize/render -> present -> destroy_surface.
// render 只把像素写进后端缓冲, 不提交到窗口; present 才把最后一帧显示出来, 所以 expose 时可以只重复 present.
// 坐标约定: Scene 是逻辑像素, SurfaceSize 是物理像素; 后端用 Frame::scale_factor 做一次映射.
// 线程约定: Renderer 在 UI 线程使用; 后端内部可以有自己的 worker, 但 trait 方法不要求 Send.
// 错误约定: 契约只暴露 RenderError, 后端自己的错误放进 RenderError::Backend, 避免把具体图形 API 泄漏到上层.

use std::error::Error;
use std::fmt;
use std::sync::Arc;

use opale_scene::{Color, Rect, Scene};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

// surface 尺寸用物理像素: 最终分配/清除/呈现的都是像素缓冲, 不是逻辑布局.
// 用 u32 和窗口系统对齐; 具体后端有上限时在 Capabilities 里报告, 并在 create/resize 时自行 clamp.
/// Physical dimensions of a render surface, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

// 不透明 ID, 后端自己分配和解释数值, 上层只负责原样传回.
/// Identifier for a surface owned by a [`Renderer`].
///
/// The value is backend-defined. It is unique among the live surfaces of one
/// renderer; a destroyed id may be reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceId(u64);

impl SurfaceId {
    /// Create a surface id from a backend-defined value.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The backend-defined value.
    pub const fn get(&self) -> u64 {
        self.0
    }
}

// 创建 surface 通常同时需要 window handle 和 display handle, 如 wgpu.
/// A native window that can back a render surface.
///
/// This is a convenience supertrait over [`HasWindowHandle`] and
/// [`HasDisplayHandle`], so a backend can obtain both handles from one object.
/// Platform window types implement it automatically.
pub trait NativeWindow: HasWindowHandle + HasDisplayHandle {}

impl<T: HasWindowHandle + HasDisplayHandle + ?Sized> NativeWindow for T {}

// capabilities 是后端自述, 不是保证. 上层用它决定是否启用局部重绘优化和限制最大大小等
/// Optional features supported by a renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    // 是否启用局部重绘优化
    /// Whether the backend honors [`Frame::damage`].
    ///
    /// When false, the backend may render the whole surface and ignore damage.
    pub damage: bool,
    // 是否限制最大尺寸
    /// Largest surface the backend can create, if limited.
    ///
    /// `None` means the backend has no explicit limit.
    pub max_surface_size: Option<SurfaceSize>,
}

// Frame 只借用 Scene, 不拥有它, 生命周期与一次 render 调用绑定, 所以可以 Copy.
// revision 是 Scene 的版本号, 不是帧序号, 后端只在场景没变时复用自己的录制结果.
/// A single frame to render.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// Display list to render.
    pub scene: &'a Scene,
    // 局部重绘范围
    /// Damaged region in logical pixels; `None` means the whole surface.
    ///
    /// The rectangle is relative to the surface's top-left corner and may be
    /// clamped by the backend. Backends without damage support may ignore it.
    pub damage: Option<Rect>,
    // 逻辑像素到物理像素的缩放因子
    /// Logical-to-physical scale factor.
    ///
    /// Must be finite and greater than zero.
    pub scale_factor: f64,
    // 清屏颜色
    /// Optional clear color in sRGB.
    ///
    /// If `Some`, the backend clears the drawable area before drawing. With
    /// `damage`, the drawable area is the damaged region; with `None`, it is
    /// the whole surface. If `None`, previous contents may be preserved.
    pub clear: Option<Color>,
    /// Scene revision this frame was built from.
    ///
    /// Backends can use it as a cache key. It is only monotonic within one
    /// `Scene` instance, so a backend that caches across frames must keep using
    /// the same `Scene` for that surface. It must equal `scene.revision()`;
    /// [`Frame::new`] fills it automatically.
    pub revision: u64,
}

impl<'a> Frame<'a> {
    /// Create a frame and copy the scene revision.
    pub fn new(
        scene: &'a Scene,
        damage: Option<Rect>,
        scale_factor: f64,
        clear: Option<Color>,
    ) -> Self {
        // 由构造函数统一填 revision, 避免调用方和 Scene 的版本号脱节.
        Self {
            scene,
            damage,
            scale_factor,
            clear,
            revision: scene.revision(),
        }
    }
}

/// Errors returned by a [`Renderer`].
#[derive(Debug)]
#[non_exhaustive]
pub enum RenderError {
    /// The surface id is not known to this renderer.
    SurfaceNotFound(SurfaceId),
    /// The requested surface size is invalid (zero, or above backend limit).
    InvalidSurfaceSize(SurfaceSize),
    /// The backend does not support the operation.
    Unsupported(String),
    /// An error from the underlying graphics API.
    Backend(Box<dyn Error + Send + Sync + 'static>),
}

impl RenderError {
    /// Wrap an error from the underlying graphics API.
    pub fn backend(error: impl Into<Box<dyn Error + Send + Sync + 'static>>) -> Self {
        Self::Backend(error.into())
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SurfaceNotFound(id) => write!(f, "surface {id:?} not found"),
            Self::InvalidSurfaceSize(size) => {
                write!(f, "invalid surface size {}x{}", size.width, size.height)
            }
            Self::Unsupported(message) => {
                write!(f, "unsupported renderer operation: {message}")
            }
            Self::Backend(error) => write!(f, "renderer backend error: {error}"),
        }
    }
}

impl Error for RenderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Backend(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// A rendering backend.
///
/// The engine owns the [`Scene`] and calls [`Renderer::render`] followed by
/// [`Renderer::present`]. Implementations own their per-surface resources.
pub trait Renderer {
    /// Create a surface for a native window.
    ///
    /// `size` is in physical pixels. Window and renderer must be used on the
    /// same thread. The renderer takes a strong reference because presenting
    /// needs the window after `create_surface` returns; it must drop the surface
    /// before the window is destroyed.
    fn create_surface(
        &mut self,
        window: Arc<dyn NativeWindow>,
        size: SurfaceSize,
    ) -> Result<SurfaceId, RenderError>;

    /// Resize an existing surface.
    ///
    /// The previous contents are invalidated. The next frame should use
    /// `damage: None` unless the backend explicitly preserves contents.
    fn resize(&mut self, id: SurfaceId, size: SurfaceSize) -> Result<(), RenderError>;

    /// Render a frame into the surface without presenting it.
    fn render(&mut self, id: SurfaceId, frame: &Frame<'_>) -> Result<(), RenderError>;

    /// Present the last rendered frame.
    ///
    /// Calling `present` repeatedly without `render` is allowed, for example
    /// on expose events; the backend presents its last frame again.
    fn present(&mut self, id: SurfaceId) -> Result<(), RenderError>;

    /// Destroy a surface and release its resources.
    ///
    /// Unknown ids are ignored.
    fn destroy_surface(&mut self, id: SurfaceId);

    /// Query backend capabilities.
    fn capabilities(&self) -> Capabilities;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_size_reports_empty() {
        // resize 过程中可能短暂出现 0 尺寸; 契约要能表达它, 由后端决定跳过还是报错.
        assert!(SurfaceSize::new(0, 1).is_empty());
        assert!(SurfaceSize::new(1, 0).is_empty());
        assert!(!SurfaceSize::new(1, 1).is_empty());
    }

    #[test]
    fn frame_new_copies_scene_revision() {
        // revision 必须跟着 Scene, 否则后端缓存会拿到旧键.
        let mut scene = Scene::new();
        scene.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::BLACK);

        let frame = Frame::new(&scene, None, 2.0, Some(Color::WHITE));

        assert_eq!(frame.revision, scene.revision());
        assert_eq!(frame.scale_factor, 2.0);
    }

    #[test]
    fn backend_error_keeps_source() {
        // source 保留原始错误, 日志和 downcast 才有东西可查.
        let error = RenderError::backend(std::io::Error::other("boom"));

        assert!(std::error::Error::source(&error).is_some());
        assert!(error.to_string().contains("boom"));
    }

    #[test]
    fn renderer_is_object_safe() {
        // facade 要存 Box<dyn Renderer>
        struct MockRenderer;

        impl Renderer for MockRenderer {
            fn create_surface(
                &mut self,
                _window: Arc<dyn NativeWindow>,
                _size: SurfaceSize,
            ) -> Result<SurfaceId, RenderError> {
                Ok(SurfaceId::new(1))
            }

            fn resize(&mut self, _id: SurfaceId, _size: SurfaceSize) -> Result<(), RenderError> {
                Ok(())
            }

            fn render(&mut self, _id: SurfaceId, _frame: &Frame<'_>) -> Result<(), RenderError> {
                Ok(())
            }

            fn present(&mut self, _id: SurfaceId) -> Result<(), RenderError> {
                Ok(())
            }

            fn destroy_surface(&mut self, _id: SurfaceId) {}

            fn capabilities(&self) -> Capabilities {
                // 默认不支持 damage
                Capabilities {
                    damage: false,
                    max_surface_size: None,
                }
            }
        }

        let renderer: Box<dyn Renderer> = Box::new(MockRenderer);

        assert!(!renderer.capabilities().damage);
    }
}
