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
    fonts_uploaded: AtomicUsize,
    frames_rendered: AtomicUsize,
    frames_presented: AtomicUsize,
    last_scene_ops: AtomicUsize,
    last_clear: RefCell<Option<Color>>,
    damage_log: RefCell<Vec<Option<Vec<opale::geometry::Rect>>>>,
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
        self.0.fonts_uploaded.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn drop_font(&mut self, _id: FontId) {}

    fn render(&mut self, _target: RenderTarget, frame: &Frame<'_>) -> Result<(), RenderError> {
        self.0.frames_rendered.fetch_add(1, Ordering::SeqCst);
        self.0
            .last_scene_ops
            .store(frame.scene.ops().len(), Ordering::SeqCst);
        *self.0.last_clear.borrow_mut() = frame.clear;
        self.0
            .damage_log
            .borrow_mut()
            .push(frame.damage.map(<[opale::geometry::Rect]>::to_vec));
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

// 验证 App 对干净帧短路重光栅化, 单控件更新下发局部脏区, 主题底色变更时强制全屏重绘.
#[test]
fn app_skips_clean_redraw_and_forwards_damage() {
    use opale::geometry::Point;
    use opale::style::ThemeMode;
    use opale_platform::event::{
        Appearance, Modifiers, PointerButton, PointerId, PointerType, SystemTheme,
    };

    struct DamageHost;

    impl Host for DamageHost {
        fn run<H: HostHandler>(
            self,
            _initial_window: WindowDescriptor,
            mut handler: H,
        ) -> Result<(), Box<dyn Error>> {
            let vp = Viewport::new(PhysicalSize::new(400, 200), 1.0);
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

            // 第 1 次重绘: 首帧全绘 (damage = None).
            handler.on_redraw(INITIAL_WINDOW_ID, vp)?;
            // 第 2 次重绘: 无任何状态变更 -> 短路跳过 render(), 仅 present().
            handler.on_redraw(INITIAL_WINDOW_ID, vp)?;

            // 点击左上角 40x40 按钮触发局部背景色变化.
            let down = PlatformEvent::PointerDown {
                window: INITIAL_WINDOW_ID,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(20.0, 20.0),
                modifiers: Modifiers::default(),
            };
            let up = PlatformEvent::PointerUp {
                window: INITIAL_WINDOW_ID,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(20.0, 20.0),
                modifiers: Modifiers::default(),
            };
            handler.on_event(down, &mut commands)?;
            handler.on_event(up, &mut commands)?;
            // 第 3 次重绘: 仅局部脏区 (<= 40x40).
            handler.on_redraw(INITIAL_WINDOW_ID, vp)?;

            // 系统主题切换改变清屏底色 -> 第 4 次重绘必须强制全屏 (damage = None).
            handler.on_event(
                PlatformEvent::ThemeChanged(SystemTheme {
                    appearance: Appearance::Light,
                    ..SystemTheme::default()
                }),
                &mut commands,
            )?;
            handler.on_redraw(INITIAL_WINDOW_ID, vp)?;
            handler.on_window_surface_destroyed(INITIAL_WINDOW_ID);
            Ok(())
        }
    }

    let counters = Rc::new(RenderCounters::default());
    App::with_backend(DamageHost, RecordingRenderer(Rc::clone(&counters)))
        .with_theme_mode(ThemeMode::System)
        .run(|| {
            let mut active = create_signal(false);
            container().align(opale::layout::Alignment::TOP_LEFT).child(
                container()
                    .size(40.0, 40.0)
                    .background(move || {
                        if active.get() {
                            Color::WHITE
                        } else {
                            Color::BLACK
                        }
                    })
                    .on_click(move || active.update(|v| *v = !*v)),
            )
        })
        .unwrap();

    // 4 次 on_redraw 中第 2 次完全干净被短路 -> render 仅 3 次, present 4 次.
    assert_eq!(counters.frames_rendered.load(Ordering::SeqCst), 3);
    assert_eq!(counters.frames_presented.load(Ordering::SeqCst), 4);

    let log = counters.damage_log.borrow();
    assert_eq!(log.len(), 3);
    assert!(log[0].is_none(), "initial frame must be full damage");
    let partial = log[1]
        .as_ref()
        .expect("single button click must produce partial damage");
    assert_eq!(partial.len(), 1);
    assert!(partial[0].width() <= 40.0 && partial[0].height() <= 40.0);
    assert!(
        log[2].is_none(),
        "clear color change on theme swap must force full damage"
    );
}

// 验证 Suspended -> Resumed 生命周期恢复后 App 自动全量重同步已注册字体并强制全屏重绘.
#[test]
fn app_resyncs_fonts_after_suspend() {
    use integration_tests::deterministic_test_font_bytes;

    struct SuspendHost;

    impl Host for SuspendHost {
        fn run<H: HostHandler>(
            self,
            _initial_window: WindowDescriptor,
            mut handler: H,
        ) -> Result<(), Box<dyn Error>> {
            let vp = Viewport::new(PhysicalSize::new(200, 100), 1.0);
            let win: Arc<dyn NativeWindow> = Arc::new(HeadlessWindow);
            handler.on_window_surface_created(INITIAL_WINDOW_ID, Arc::clone(&win), vp)?;
            let mut commands = Vec::new();
            handler.on_event(
                PlatformEvent::WindowCreated {
                    window: INITIAL_WINDOW_ID,
                    viewport: vp,
                },
                &mut commands,
            )?;
            handler.on_redraw(INITIAL_WINDOW_ID, vp)?;

            // 模拟挂起 -> 恢复并重建表面: 下一帧必须重新上传所有已注册字体并强制全屏重绘.
            handler.on_event(PlatformEvent::Suspended, &mut commands)?;
            handler.on_window_surface_destroyed(INITIAL_WINDOW_ID);
            handler.on_event(PlatformEvent::Resumed, &mut commands)?;
            handler.on_window_surface_created(INITIAL_WINDOW_ID, win, vp)?;
            handler.on_redraw(INITIAL_WINDOW_ID, vp)?;
            handler.on_window_surface_destroyed(INITIAL_WINDOW_ID);
            Ok(())
        }
    }

    let counters = Rc::new(RenderCounters::default());
    let mut text = opale_text_parley::ParleyTextSystem::empty();
    text.register_font_bytes(deterministic_test_font_bytes());

    App::with_backend(SuspendHost, RecordingRenderer(Rc::clone(&counters)))
        .with_text_system(text)
        .run(|| label("Resume").family(opale::text::FontFamily::named("OpaleTest")))
        .unwrap();

    // 首帧上传 1 次, Suspended -> Resumed 后全量重同步再上传 1 次.
    assert_eq!(counters.fonts_uploaded.load(Ordering::SeqCst), 2);
    assert_eq!(counters.frames_rendered.load(Ordering::SeqCst), 2);
    assert!(counters.damage_log.borrow().iter().all(Option::is_none));
}
