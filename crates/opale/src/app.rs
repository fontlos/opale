//! The application driver: pluggable host, reactive runtime, headless engine,
//! and renderer composition.

use std::cell::RefCell;
use std::collections::HashMap;
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;

use opale_async::AsyncRuntime;
use opale_core::tree::DirtyFlags;
use opale_core::{Engine, PatchQueue, UiTree};
use opale_platform::event::Appearance;
use opale_platform::{
    Host, HostCommand, HostHandler, INITIAL_WINDOW_ID, NativeWindow, PlatformEvent, Viewport,
    WakeHandle, WindowDescriptor, WindowId,
};
use opale_reactive::ReactiveRuntime;
use opale_render::{Frame, RenderError, RenderTarget, Renderer, SurfaceId};
use opale_text::TextSystem;

use opale_view::mount::{
    SharedPatchQueue, SharedTextSystem, View, drain_patches_until_quiescent,
    mount_root_view_with_text, shared_text_system,
};
use opale_view::theme::{Theme, ThemeController, ThemeMode};

/// Default platform [`Host`] selected by crate features (`WinitHost` when `host-winit`
/// is enabled, otherwise [`NoopHost`](opale_platform::NoopHost)).
#[cfg(feature = "host-winit")]
pub type DefaultHost = opale_host_winit::WinitHost;

/// Default platform [`Host`] selected by crate features (`WinitHost` when `host-winit`
/// is enabled, otherwise [`NoopHost`](opale_platform::NoopHost)).
#[cfg(not(feature = "host-winit"))]
pub type DefaultHost = opale_platform::NoopHost;

/// Default [`Renderer`] selected by crate features (`CpuRenderer` when `render-vello-cpu`
/// is enabled, otherwise [`NoopRenderer`](opale_render::NoopRenderer)).
#[cfg(feature = "render-vello-cpu")]
pub type DefaultRenderer = opale_render_vello_cpu::CpuRenderer;

/// Default [`Renderer`] selected by crate features (`CpuRenderer` when `render-vello-cpu`
/// is enabled, otherwise [`NoopRenderer`](opale_render::NoopRenderer)).
#[cfg(not(feature = "render-vello-cpu"))]
pub type DefaultRenderer = opale_render::NoopRenderer;

/// Default [`TextSystem`] selected by crate features (`ParleyTextSystem` when `text-parley`
/// is enabled, otherwise [`NoopTextSystem`](opale_text::NoopTextSystem)).
#[cfg(feature = "text-parley")]
pub type DefaultTextSystem = opale_text_parley::ParleyTextSystem;

/// Default [`TextSystem`] selected by crate features (`ParleyTextSystem` when `text-parley`
/// is enabled, otherwise [`NoopTextSystem`](opale_text::NoopTextSystem)).
#[cfg(not(feature = "text-parley"))]
pub type DefaultTextSystem = opale_text::NoopTextSystem;

/// Upload any newly discovered fonts queued by `text` to `renderer`.
pub fn sync_pending_fonts<R: Renderer + ?Sized>(
    text: &SharedTextSystem,
    renderer: &mut R,
) -> Result<(), RenderError> {
    let pending = text.borrow_mut().drain_pending_fonts();
    for (font_id, font_data) in pending {
        renderer.upload_font(font_id, &font_data)?;
    }
    Ok(())
}

struct AppRunner<R> {
    runtime: ReactiveRuntime,
    async_rt: AsyncRuntime,
    theme_controller: ThemeController,
    window_patches: HashMap<WindowId, SharedPatchQueue>,
    text: SharedTextSystem,
    initial_tree: Option<UiTree>,
    engine: Engine,
    renderer: R,
    surfaces: HashMap<WindowId, SurfaceId>,
    transparent_window: bool,
}

impl<R> AppRunner<R> {
    fn new(renderer: R) -> Self {
        let runtime = ReactiveRuntime::new();
        let async_rt = AsyncRuntime::new();
        // 将 AsyncRuntime 与根 Theme / ThemeController 挂到根作用域上下文, 供所有视图直接读取与切换.
        let theme_controller = runtime.enter(|| {
            let root = runtime.root_scope();
            root.provide_context(async_rt.clone());
            ThemeController::new_on_scope(root)
        });

        Self {
            runtime,
            async_rt,
            theme_controller,
            window_patches: HashMap::new(),
            text: shared_text_system(DefaultTextSystem::default()),
            initial_tree: None,
            engine: Engine::new(),
            renderer,
            surfaces: HashMap::new(),
            transparent_window: false,
        }
    }

    fn with_renderer<R2>(self, renderer: R2) -> AppRunner<R2> {
        AppRunner {
            runtime: self.runtime,
            async_rt: self.async_rt,
            theme_controller: self.theme_controller,
            window_patches: self.window_patches,
            text: self.text,
            initial_tree: self.initial_tree,
            engine: self.engine,
            renderer,
            surfaces: HashMap::new(),
            transparent_window: self.transparent_window,
        }
    }

    fn pump_async_and_patches(&mut self, commands: &mut Vec<HostCommand>) {
        // 交替驱动异步任务与各窗口独立补丁队列直到静止: 既保证 Show/ForEach 新挂载当帧生效,
        // 也确保多窗口共享信号/主题变更时所有受影响窗口都能准确落盘并重绘.
        for _ in 0..8 {
            let did_async = self.runtime.batch(|| self.async_rt.pump(commands));
            let mut touched = DirtyFlags::NONE;
            for window_id in self.engine.window_ids() {
                touched |= self.flush_reactive_patches(window_id, commands);
            }
            if !did_async && touched.is_empty() {
                break;
            }
        }
    }

    fn flush_reactive_patches(
        &mut self,
        window_id: WindowId,
        commands: &mut Vec<HostCommand>,
    ) -> DirtyFlags {
        let Some(patches) = self.window_patches.get(&window_id) else {
            return DirtyFlags::NONE;
        };
        let runtime = &self.runtime;
        self.engine
            .flush_window_with(window_id, commands, |tree, viewport, cmds| {
                let touched = drain_patches_until_quiescent(runtime, tree, patches);
                if !touched.is_empty() {
                    // 对账禁用/隐藏/移除导致的焦点, 悬停与光标状态, 同 batch 刷出衍生信号.
                    runtime.batch(|| {
                        tree.reconcile_interaction(window_id, viewport, cmds);
                    });
                }
                touched
            })
    }
}

impl<R: Renderer> HostHandler for AppRunner<R> {
    fn on_ready(&mut self, wake: WakeHandle) {
        self.async_rt.attach_wake(wake);
    }

    fn on_window_surface_created(
        &mut self,
        window_id: WindowId,
        window: Arc<dyn NativeWindow>,
        viewport: Viewport,
    ) -> Result<(), Box<dyn Error>> {
        if window_id == INITIAL_WINDOW_ID
            && self.engine.tree(window_id).is_none()
            && let Some(tree) = self.initial_tree.take()
        {
            self.engine.add_window(window_id, tree, viewport);
        }

        if let Some(previous) = self.surfaces.remove(&window_id) {
            self.renderer.destroy_surface(previous);
        }
        let surface_id = self
            .renderer
            .create_surface(window, viewport.physical_size())?;
        self.surfaces.insert(window_id, surface_id);

        Ok(())
    }

    fn on_window_surface_destroyed(&mut self, window_id: WindowId) {
        if let Some(surface) = self.surfaces.remove(&window_id) {
            self.renderer.destroy_surface(surface);
        }
    }

    fn on_event(
        &mut self,
        event: PlatformEvent,
        commands: &mut Vec<HostCommand>,
    ) -> Result<(), Box<dyn Error>> {
        if let PlatformEvent::WindowResized { window, viewport } = &event
            && let Some(&surface) = self.surfaces.get(window)
        {
            self.renderer
                .resize_surface(surface, viewport.physical_size())?;
        }

        if let PlatformEvent::TimerFired(timer_id) = &event {
            self.async_rt.fire_timer(*timer_id);
        }

        if let PlatformEvent::WindowClosed { window } = &event {
            self.window_patches.remove(window);
        }

        // 将单次输入事件的全部信号写入自动合并在一次 batch flush 内.
        self.runtime.batch(|| {
            if let PlatformEvent::ThemeChanged(sys_theme) = &event {
                let dark = !matches!(sys_theme.appearance, Appearance::Light);
                self.theme_controller.apply_system_appearance(dark);
            }
            self.engine.handle_event(&event, commands);
        });

        self.pump_async_and_patches(commands);

        Ok(())
    }

    fn on_redraw(
        &mut self,
        window_id: WindowId,
        _viewport: Viewport,
    ) -> Result<(), Box<dyn Error>> {
        let Some(&surface) = self.surfaces.get(&window_id) else {
            return Ok(());
        };
        let Some((scene, viewport)) = self.engine.prepare_frame(window_id) else {
            return Ok(());
        };
        // 按需将本帧排版首次命中的字体上传到渲染器, 再提交渲染.
        // 非透明窗口自动以根主题 backdrop 作为清屏底色, 无需在每个根视图手写背景容器.
        sync_pending_fonts(&self.text, &mut self.renderer)?;

        let clear = (!self.transparent_window).then(|| self.theme_controller.backdrop_color());
        let frame = Frame::new(scene, None, viewport.scale_factor(), clear);
        self.renderer
            .render(RenderTarget::Window(surface), &frame)?;
        self.renderer.present(surface)?;

        Ok(())
    }
}

/// The application entry point parameterized by a pluggable [`Host`] and [`Renderer`].
///
/// `App` is the composition root wiring the platform host, [`ReactiveRuntime`],
/// deferred [`PatchQueue`], [`TextSystem`], multi-window headless [`Engine`],
/// and a rendering backend via zero-cost static dispatch. By default it uses
/// [`DefaultHost`] and [`DefaultRenderer`]; call [`App::with_backend`],
/// [`App::with_host`], or [`App::with_renderer`] to plug in custom backends
/// (including `Box<dyn Renderer>` when runtime backend selection is desired).
pub struct App<H = DefaultHost, R = DefaultRenderer> {
    window: WindowDescriptor,
    host: H,
    runner: AppRunner<R>,
}

impl App<DefaultHost, DefaultRenderer> {
    /// Create a new application using the feature-selected default [`Host`] and [`Renderer`].
    pub fn new() -> Self {
        Self::with_backend(DefaultHost::default(), DefaultRenderer::default())
    }
}

impl Default for App<DefaultHost, DefaultRenderer> {
    fn default() -> Self {
        Self::new()
    }
}

impl<H: Host, R: Renderer> App<H, R> {
    /// Create a new application with explicit pluggable `host` and `renderer` backends.
    pub fn with_backend(host: H, renderer: R) -> Self {
        Self {
            window: WindowDescriptor::default(),
            host,
            runner: AppRunner::new(renderer),
        }
    }

    /// Replace the platform [`Host`] backend without virtual dispatch overhead.
    pub fn with_host<H2: Host>(self, host: H2) -> App<H2, R> {
        App {
            window: self.window,
            host,
            runner: self.runner,
        }
    }

    /// Replace the [`Renderer`] backend without virtual dispatch overhead.
    pub fn with_renderer<R2: Renderer>(self, renderer: R2) -> App<H, R2> {
        App {
            window: self.window,
            host: self.host,
            runner: self.runner.with_renderer(renderer),
        }
    }

    /// Replace the initial window descriptor.
    pub fn with_window(mut self, window: WindowDescriptor) -> Self {
        self.window = window;
        self
    }

    /// Set the application's theme selection mode (`Dark`, `Light`, or `System`).
    ///
    /// When set to [`ThemeMode::System`], OS appearance changes (`PlatformEvent::ThemeChanged`)
    /// automatically hot-swap the root [`Theme`] signal without rebuilding the view tree.
    pub fn with_theme_mode(self, mode: ThemeMode) -> Self {
        self.runner.runtime.enter(|| {
            self.runner.theme_controller.set_mode(mode);
        });
        self
    }

    /// Set an explicit custom root [`Theme`] (disabling automatic OS dark/light overrides).
    pub fn with_theme(self, theme: Theme) -> Self {
        self.runner.runtime.enter(|| {
            self.runner.theme_controller.set_theme(theme);
        });
        self
    }

    /// Replace the [`TextSystem`] backend used for text shaping and font discovery.
    pub fn with_text_system(mut self, text: impl TextSystem + 'static) -> Self {
        self.runner.text = shared_text_system(text);
        self
    }

    /// Register custom in-memory OpenType/TrueType font bytes (`ttf`, `otf`, `ttc`, `otc`).
    pub fn with_font_bytes(self, bytes: impl Into<Arc<[u8]>>) -> Self {
        self.runner
            .text
            .borrow_mut()
            .register_font_bytes(bytes.into());
        self
    }

    /// Mount a declarative reactive [`View`] and run the configured [`Host`] event loop.
    ///
    /// `builder` runs inside the runtime's root scope so implicit reactive
    /// constructors (`create_signal`, `create_memo`, `create_effect`) bind automatically.
    pub fn run<V: View>(mut self, builder: impl FnOnce() -> V) -> Result<(), Box<dyn Error>> {
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let tree =
            mount_root_view_with_text(&self.runner.runtime, &patches, &self.runner.text, builder);
        self.runner
            .window_patches
            .insert(INITIAL_WINDOW_ID, patches);
        self.runner.transparent_window = self.window.transparent();
        self.runner.initial_tree = Some(tree);
        self.host.run(self.window, self.runner)
    }

    /// Run the configured [`Host`] event loop with a low-level prebuilt [`UiTree`]
    /// for the initial window.
    pub fn run_tree(mut self, tree: UiTree) -> Result<(), Box<dyn Error>> {
        self.runner.transparent_window = self.window.transparent();
        self.runner.initial_tree = Some(tree);
        self.host.run(self.window, self.runner)
    }
}

impl<H, R: Renderer> HostHandler for App<H, R> {
    fn on_ready(&mut self, wake: WakeHandle) {
        self.runner.on_ready(wake);
    }

    fn on_window_surface_created(
        &mut self,
        window_id: WindowId,
        window: Arc<dyn NativeWindow>,
        viewport: Viewport,
    ) -> Result<(), Box<dyn Error>> {
        self.runner
            .on_window_surface_created(window_id, window, viewport)
    }

    fn on_window_surface_destroyed(&mut self, window_id: WindowId) {
        self.runner.on_window_surface_destroyed(window_id);
    }

    fn on_event(
        &mut self,
        event: PlatformEvent,
        commands: &mut Vec<HostCommand>,
    ) -> Result<(), Box<dyn Error>> {
        self.runner.on_event(event, commands)
    }

    fn on_redraw(&mut self, window_id: WindowId, viewport: Viewport) -> Result<(), Box<dyn Error>> {
        self.runner.on_redraw(window_id, viewport)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use opale_platform::event::{Appearance, SystemTheme};
    use opale_platform::window::PhysicalSize;
    use opale_reactive::create_signal;
    use opale_render::{Capabilities, NoopRenderer, OffscreenId, RgbaImage};
    use opale_scene::Color;
    use opale_scene::resource::{FontData, FontId, ImageData, ImageId};

    use super::*;
    use crate::style::{use_theme, use_theme_controller};
    use crate::task::{create_signal_sender, sleep, spawn_local};
    use crate::view::{Styled, container};

    fn mount_app_window_with_id<H, R, V: View>(
        app: &mut App<H, R>,
        window_id: WindowId,
        builder: impl FnOnce() -> V,
    ) {
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let tree =
            mount_root_view_with_text(&app.runner.runtime, &patches, &app.runner.text, builder);
        let vp = Viewport::new(PhysicalSize::new(200, 100), 1.0);
        app.runner.window_patches.insert(window_id, patches);
        app.runner.engine.add_window(window_id, tree, vp);
    }

    fn mount_app_window<H, R, V: View>(app: &mut App<H, R>, builder: impl FnOnce() -> V) {
        mount_app_window_with_id(app, INITIAL_WINDOW_ID, builder);
    }

    #[test]
    fn app_theme_changed_follows_system_mode_and_respects_explicit_or_custom_modes() {
        let mut app = App::new().with_theme_mode(ThemeMode::System);
        mount_app_window(&mut app, || {
            let theme = use_theme();
            container()
                .size(40.0, 40.0)
                .background(move || theme.with(|t| t.colors.surface))
        });

        let light_event = PlatformEvent::ThemeChanged(SystemTheme {
            appearance: Appearance::Light,
            accent_color: None,
            reduced_motion: false,
        });
        let dark_event = PlatformEvent::ThemeChanged(SystemTheme {
            appearance: Appearance::Dark,
            accent_color: None,
            reduced_motion: false,
        });

        // 1. ThemeMode::System 收到系统浅色通知 -> 切换为浅色主题并请求重绘.
        let mut commands = Vec::new();
        app.on_event(light_event.clone(), &mut commands).unwrap();
        assert!(!app.runner.runtime.enter(|| use_theme().with(|t| t.is_dark)));
        assert!(commands.contains(&HostCommand::RequestRedraw(INITIAL_WINDOW_ID)));

        // 2. 切换为显式 ThemeMode::Dark 后, 系统浅色事件不再覆盖主题.
        app.runner
            .runtime
            .enter(|| use_theme_controller().set_mode(ThemeMode::Dark));
        let _ = app
            .runner
            .flush_reactive_patches(INITIAL_WINDOW_ID, &mut commands);
        commands.clear();
        app.on_event(light_event.clone(), &mut commands).unwrap();
        assert!(app.runner.runtime.enter(|| use_theme().with(|t| t.is_dark)));
        assert!(commands.is_empty());

        // 3. 自定义主题也不受系统深/浅色通知覆盖.
        let mut custom = Theme::light();
        custom.colors.primary = Color::from_rgb8(12, 34, 56);
        let mut custom_app = App::new().with_theme(custom);
        mount_app_window(&mut custom_app, || container().size(20.0, 20.0));
        commands.clear();
        custom_app.on_event(dark_event, &mut commands).unwrap();
        assert_eq!(
            custom_app
                .runner
                .runtime
                .enter(|| use_theme().with(|t| t.colors.primary)),
            Color::from_rgb8(12, 34, 56)
        );
    }

    #[test]
    fn app_timer_fired_and_wake_pump_async_tasks_and_request_redraw() {
        struct CountingWake(Arc<AtomicUsize>);
        impl opale_platform::wake::WakeBackend for CountingWake {
            fn wake(&self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let mut app = App::new();
        let wakes = Arc::new(AtomicUsize::new(0));
        app.on_ready(WakeHandle::new(CountingWake(Arc::clone(&wakes))));

        let mut external_tx = None;
        let mut value_sig = None;
        mount_app_window(&mut app, || {
            let mut count = create_signal(0_u32);
            let tx = create_signal_sender(count);
            external_tx = Some(tx);
            value_sig = Some(count);

            spawn_local(async move {
                sleep(Duration::from_millis(50)).await;
                count.set(10);
            });

            container().size(40.0, 40.0).background(move || {
                if count.get() > 0 {
                    Color::WHITE
                } else {
                    Color::BLACK
                }
            })
        });
        let tx = external_tx.unwrap();
        let count = value_sig.unwrap();

        // 1. 收到 Resumed 后泵出 spawn_local 的 ScheduleTimer 命令.
        let mut commands = Vec::new();
        app.on_event(PlatformEvent::Resumed, &mut commands).unwrap();
        let timer_id = commands
            .iter()
            .find_map(|cmd| match cmd {
                HostCommand::ScheduleTimer { id, .. } => Some(*id),
                _ => None,
            })
            .expect("expected ScheduleTimer from spawn_local sleep");

        // 2. 派发 TimerFired -> 恢复异步任务写入信号并自动产出 RequestRedraw.
        commands.clear();
        app.on_event(PlatformEvent::TimerFired(timer_id), &mut commands)
            .unwrap();
        assert_eq!(app.runner.runtime.enter(|| count.get()), 10);
        assert!(commands.contains(&HostCommand::RequestRedraw(INITIAL_WINDOW_ID)));

        // 3. 跨线程 SignalSender 推送 -> 触发 WakeHandle, 派发 PlatformEvent::Wake 后落盘并重绘.
        commands.clear();
        assert!(tx.send(42));
        assert!(wakes.load(Ordering::SeqCst) >= 1);
        app.on_event(PlatformEvent::Wake, &mut commands).unwrap();
        assert_eq!(app.runner.runtime.enter(|| count.get()), 42);
    }

    #[test]
    fn app_window_agnostic_events_flush_patches_across_all_windows() {
        let mut app = App::new().with_theme_mode(ThemeMode::System);
        let second_win = WindowId::new(2);

        mount_app_window_with_id(&mut app, INITIAL_WINDOW_ID, || {
            let theme = use_theme();
            container()
                .size(40.0, 40.0)
                .background(move || theme.with(|t| t.colors.surface))
        });
        mount_app_window_with_id(&mut app, second_win, || {
            let theme = use_theme();
            container()
                .size(40.0, 40.0)
                .background(move || theme.with(|t| t.colors.surface))
        });

        let mut commands = Vec::new();
        app.on_event(
            PlatformEvent::ThemeChanged(SystemTheme {
                appearance: Appearance::Light,
                accent_color: None,
                reduced_motion: false,
            }),
            &mut commands,
        )
        .unwrap();

        assert!(commands.contains(&HostCommand::RequestRedraw(INITIAL_WINDOW_ID)));
        assert!(commands.contains(&HostCommand::RequestRedraw(second_win)));
    }

    #[test]
    fn app_runs_end_to_end_with_custom_pluggable_host_and_renderer() {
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

            fn resize_surface(
                &mut self,
                _id: SurfaceId,
                _size: PhysicalSize,
            ) -> Result<(), RenderError> {
                self.0.surfaces_resized.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }

            fn destroy_surface(&mut self, _id: SurfaceId) {
                self.0.surfaces_destroyed.fetch_add(1, Ordering::SeqCst);
            }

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
                Err(RenderError::Unsupported("mock".to_owned()))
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
                frame: &Frame<'_>,
            ) -> Result<(), RenderError> {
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
                let win: Arc<dyn NativeWindow> = Arc::new(opale_platform::HeadlessWindow);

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

        // 1. 静态泛型插拔 (零虚表开销): 自定义 Host + 自定义 Renderer, 默认携带主题 backdrop 清屏色.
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
        let boxed_renderer: Box<dyn Renderer> =
            Box::new(RecordingRenderer(Rc::clone(&boxed_counters)));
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
                style: &opale_text::TextStyle,
                _max_width: Option<f32>,
            ) -> opale_text::TextLayout {
                self.layouts.fetch_add(1, Ordering::SeqCst);
                opale_text::TextLayout::empty(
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
            .run(|| crate::view::label("Custom Text Backend"))
            .unwrap();
        assert!(text_layouts.load(Ordering::SeqCst) >= 1);
    }
}
