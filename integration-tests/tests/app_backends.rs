//! End-to-end integration tests for pluggable `Host`, `Renderer`, and `TextSystem` backends on `App`.

#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use opale::engine::TextSystem;
use opale::host::{HeadlessWindow, Host, HostHandler, INITIAL_WINDOW_ID};
use opale::prelude::*;
use opale::render::{
    Capabilities, Frame, NoopRenderer, OffscreenId, RenderError, RenderTarget, Renderer, RgbaImage,
    SurfaceId,
};
use opale::style::Theme;
use opale::window::{PhysicalSize, Viewport};
use opale_platform::{NativeWindow, PlatformEvent};
use opale_scene::resource::{FontData, FontId, ImageData, ImageId};

#[derive(Default)]
struct RenderCounters {
    surfaces_created: AtomicUsize,
    surfaces_resized: AtomicUsize,
    surfaces_destroyed: AtomicUsize,
    frames_rendered: AtomicUsize,
    frames_presented: AtomicUsize,
    last_scene_ops: AtomicUsize,
    last_clear: RefCell<Option<Color>>,
}

struct RecordingRenderer(Rc<RenderCounters>);

impl Renderer for RecordingRenderer {
    fn create_surface(
        &mut self,
        _window: Arc<dyn NativeWindow>,
        _size: PhysicalSize,
    ) -> Result<SurfaceId, RenderError> {
        self.0.surfaces_created.fetch_add(1, Ordering::SeqCst);
        Ok(SurfaceId::new(7))
    }

    fn resize_surface(&mut self, _id: SurfaceId, _size: PhysicalSize) -> Result<(), RenderError> {
        self.0.surfaces_resized.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn destroy_surface(&mut self, _id: SurfaceId) {
        self.0.surfaces_destroyed.fetch_add(1, Ordering::SeqCst);
    }

    fn create_offscreen(&mut self, _size: PhysicalSize) -> Result<OffscreenId, RenderError> {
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
        Err(RenderError::Unsupported("mock".to_owned()))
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

    fn render(&mut self, _target: RenderTarget, frame: &Frame<'_>) -> Result<(), RenderError> {
        self.0.frames_rendered.fetch_add(1, Ordering::SeqCst);
        self.0
            .last_scene_ops
            .store(frame.scene.ops().len(), Ordering::SeqCst);
        *self.0.last_clear.borrow_mut() = frame.clear;
        Ok(())
    }

    fn present(&mut self, _id: SurfaceId) -> Result<(), RenderError> {
        self.0.frames_presented.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
}

struct ScriptedHost {
    seen_title: Rc<RefCell<String>>,
}

impl Host for ScriptedHost {
    fn run<H: HostHandler>(
        self,
        initial_window: WindowDescriptor,
        mut handler: H,
    ) -> Result<(), Box<dyn Error>> {
        *self.seen_title.borrow_mut() = initial_window.title().to_owned();
        let vp = Viewport::new(PhysicalSize::new(320, 200), 1.0);
        let resized_vp = Viewport::new(PhysicalSize::new(640, 400), 2.0);
        let win: Arc<dyn NativeWindow> = Arc::new(HeadlessWindow);

        handler.on_window_surface_created(INITIAL_WINDOW_ID, win, vp)?;
        let mut commands = Vec::new();
        handler.on_event(
            PlatformEvent::WindowCreated {
                window: INITIAL_WINDOW_ID,
                viewport: vp,
            },
            &mut commands,
        )?;
        handler.on_redraw(INITIAL_WINDOW_ID, vp)?;
        handler.on_event(
            PlatformEvent::WindowResized {
                window: INITIAL_WINDOW_ID,
                viewport: resized_vp,
            },
            &mut commands,
        )?;
        handler.on_redraw(INITIAL_WINDOW_ID, resized_vp)?;
        handler.on_window_surface_destroyed(INITIAL_WINDOW_ID);
        Ok(())
    }
}

// 验证自定义 Host / Renderer (含静态泛型与动态 Box<dyn Renderer>) / TextSystem 的端到端插拔与清屏色行为.
#[test]
fn pluggable_host_renderer_and_text_system() {
    // 1. 静态泛型插拔 (零虚表开销), 默认非透明窗口携带主题 backdrop 清屏色.
    let counters = Rc::new(RenderCounters::default());
    let seen_title = Rc::new(RefCell::new(String::new()));
    App::with_backend(
        ScriptedHost {
            seen_title: Rc::clone(&seen_title),
        },
        RecordingRenderer(Rc::clone(&counters)),
    )
    .with_window(WindowDescriptor::new().with_title("Custom Backend"))
    .run(|| container().size(80.0, 40.0).background(Color::WHITE))
    .unwrap();

    assert_eq!(seen_title.borrow().as_str(), "Custom Backend");
    assert_eq!(counters.surfaces_created.load(Ordering::SeqCst), 1);
    assert_eq!(counters.surfaces_resized.load(Ordering::SeqCst), 1);
    assert_eq!(counters.surfaces_destroyed.load(Ordering::SeqCst), 1);
    assert_eq!(counters.frames_rendered.load(Ordering::SeqCst), 2);
    assert_eq!(counters.frames_presented.load(Ordering::SeqCst), 2);
    assert!(counters.last_scene_ops.load(Ordering::SeqCst) > 0);
    assert_eq!(
        *counters.last_clear.borrow(),
        Some(Theme::dark().colors.backdrop)
    );

    // 2. 透明窗口跳过主题 backdrop 清屏 (clear = None), 动态 Box<dyn Renderer> 正常转发.
    let boxed_counters = Rc::new(RenderCounters::default());
    let boxed_renderer: Box<dyn Renderer> = Box::new(RecordingRenderer(Rc::clone(&boxed_counters)));
    App::new()
        .with_window(WindowDescriptor::new().with_transparent(true))
        .with_host(ScriptedHost {
            seen_title: Rc::new(RefCell::new(String::new())),
        })
        .with_renderer(boxed_renderer)
        .run(|| container().size(20.0, 20.0).background(Color::BLACK))
        .unwrap();
    assert_eq!(boxed_counters.frames_presented.load(Ordering::SeqCst), 2);
    assert_eq!(*boxed_counters.last_clear.borrow(), None);

    // 3. NoopRenderer + 自定义 TextSystem 插拔验证.
    #[derive(Debug, Default)]
    struct CountingTextSystem {
        layouts: Arc<AtomicUsize>,
    }
    impl TextSystem for CountingTextSystem {
        fn register_font_bytes(&mut self, _bytes: Arc<[u8]>) -> usize {
            0
        }
        fn layout(
            &mut self,
            _text: &str,
            style: &opale::text::TextStyle,
            _max_width: Option<f32>,
        ) -> opale::engine::TextLayout {
            self.layouts.fetch_add(1, Ordering::SeqCst);
            opale::engine::TextLayout::empty(
                style
                    .line_height
                    .resolve_fallback(style.sanitized_font_size()),
            )
        }
        fn drain_pending_fonts(&mut self) -> Vec<(FontId, FontData)> {
            Vec::new()
        }
        fn registered_fonts(&self) -> &[(FontId, FontData)] {
            &[]
        }
        fn has_pending_fonts(&self) -> bool {
            false
        }
        fn font_count(&self) -> usize {
            0
        }
    }

    let text_layouts = Arc::new(AtomicUsize::new(0));
    let noop_host = ScriptedHost {
        seen_title: Rc::new(RefCell::new(String::new())),
    };
    App::with_backend(noop_host, NoopRenderer::new())
        .with_text_system(CountingTextSystem {
            layouts: Arc::clone(&text_layouts),
        })
        .run(|| label("Custom Text Backend"))
        .unwrap();
    assert!(text_layouts.load(Ordering::SeqCst) >= 1);
}
