//! The application driver: host, reactive runtime, headless engine, and renderer composition.

use std::cell::RefCell;
use std::collections::HashMap;
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;

use opale_async::AsyncRuntime;
use opale_core::tree::DirtyFlags;
use opale_core::{Engine, PatchQueue, UiTree};
use opale_host_winit::{HostHandler, INITIAL_WINDOW_ID};
use opale_platform::event::Appearance;
use opale_platform::{
    HostCommand, NativeWindow, PlatformEvent, Viewport, WakeHandle, WindowDescriptor, WindowId,
};
use opale_reactive::ReactiveRuntime;
use opale_text::TextSystem;

#[cfg(feature = "render-vello-cpu")]
use opale_render::{Frame, RenderError, RenderTarget, Renderer, SurfaceId};
#[cfg(feature = "render-vello-cpu")]
use opale_render_vello_cpu::CpuRenderer;

use crate::mount::{
    SharedPatchQueue, SharedTextSystem, View, drain_patches_until_quiescent,
    mount_root_view_with_text,
};
use crate::theme::{Theme, ThemeController, ThemeMode};

/// Upload any newly discovered fonts queued by `text` to `renderer`.
#[cfg(feature = "render-vello-cpu")]
pub fn sync_pending_fonts(
    text: &SharedTextSystem,
    renderer: &mut dyn Renderer,
) -> Result<(), RenderError> {
    let pending = text.borrow_mut().drain_pending_fonts();
    for (font_id, font_data) in pending {
        renderer.upload_font(font_id, &font_data)?;
    }
    Ok(())
}

/// The application entry point.
///
/// `App` is the composition root wiring the platform host, [`ReactiveRuntime`],
/// deferred [`PatchQueue`], [`TextSystem`], multi-window headless [`Engine`],
/// and the rendering backend. Call [`App::run`] for declarative reactive UIs or
/// [`App::run_tree`] for a low-level prebuilt [`UiTree`].
pub struct App {
    window: WindowDescriptor,
    runtime: ReactiveRuntime,
    async_rt: AsyncRuntime,
    theme_controller: ThemeController,
    window_patches: HashMap<WindowId, SharedPatchQueue>,
    text: SharedTextSystem,
    initial_tree: Option<UiTree>,
    engine: Engine,
    #[cfg(feature = "render-vello-cpu")]
    renderer: CpuRenderer,
    #[cfg(feature = "render-vello-cpu")]
    surfaces: HashMap<WindowId, SurfaceId>,
}

impl App {
    /// Create a new application with a default window descriptor.
    pub fn new() -> Self {
        let runtime = ReactiveRuntime::new();
        let async_rt = AsyncRuntime::new();
        // 将 AsyncRuntime 与根 Theme / ThemeController 挂到根作用域上下文, 供所有视图直接读取与切换.
        let theme_controller = runtime.enter(|| {
            let root = runtime.root_scope();
            root.provide_context(async_rt.clone());
            ThemeController::new_on_scope(root)
        });

        Self {
            window: WindowDescriptor::default(),
            runtime,
            async_rt,
            theme_controller,
            window_patches: HashMap::new(),
            text: Rc::new(RefCell::new(TextSystem::default())),
            initial_tree: None,
            engine: Engine::new(),
            #[cfg(feature = "render-vello-cpu")]
            renderer: CpuRenderer::new(),
            #[cfg(feature = "render-vello-cpu")]
            surfaces: HashMap::new(),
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
        self.runtime.enter(|| {
            self.theme_controller.set_mode(mode);
        });
        self
    }

    /// Set an explicit custom root [`Theme`] (disabling automatic OS dark/light overrides).
    pub fn with_theme(self, theme: Theme) -> Self {
        self.runtime.enter(|| {
            self.theme_controller.set_theme(theme);
        });
        self
    }

    /// Register custom in-memory OpenType/TrueType font bytes (`ttf`, `otf`, `ttc`, `otc`).
    pub fn with_font_bytes(self, bytes: impl Into<Arc<[u8]>>) -> Self {
        self.text.borrow_mut().register_font_bytes(bytes);
        self
    }

    /// Mount a declarative reactive [`View`] and run the platform event loop.
    ///
    /// `builder` runs inside the runtime's root scope so implicit reactive
    /// constructors (`create_signal`, `create_memo`, `create_effect`) bind automatically.
    pub fn run<V: View>(mut self, builder: impl FnOnce() -> V) -> Result<(), Box<dyn Error>> {
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let tree = mount_root_view_with_text(&self.runtime, &patches, &self.text, builder);
        self.window_patches.insert(INITIAL_WINDOW_ID, patches);
        self.initial_tree = Some(tree);
        let descriptor = self.window.clone();
        opale_host_winit::run_with(descriptor, self)
    }

    /// Run the event loop with a low-level prebuilt [`UiTree`] for the initial window.
    pub fn run_tree(mut self, tree: UiTree) -> Result<(), Box<dyn Error>> {
        self.initial_tree = Some(tree);
        let descriptor = self.window.clone();
        opale_host_winit::run_with(descriptor, self)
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

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl HostHandler for App {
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

        #[cfg(feature = "render-vello-cpu")]
        {
            if let Some(previous) = self.surfaces.remove(&window_id) {
                self.renderer.destroy_surface(previous);
            }
            let surface_id = self
                .renderer
                .create_surface(window, viewport.physical_size())?;
            self.surfaces.insert(window_id, surface_id);
        }
        #[cfg(not(feature = "render-vello-cpu"))]
        let _ = window;

        Ok(())
    }

    fn on_window_surface_destroyed(&mut self, window_id: WindowId) {
        #[cfg(feature = "render-vello-cpu")]
        if let Some(surface) = self.surfaces.remove(&window_id) {
            self.renderer.destroy_surface(surface);
        }
        #[cfg(not(feature = "render-vello-cpu"))]
        let _ = window_id;
    }

    fn on_event(
        &mut self,
        event: PlatformEvent,
        commands: &mut Vec<HostCommand>,
    ) -> Result<(), Box<dyn Error>> {
        if let PlatformEvent::WindowResized { window, viewport } = &event {
            #[cfg(feature = "render-vello-cpu")]
            if let Some(&surface) = self.surfaces.get(window) {
                self.renderer
                    .resize_surface(surface, viewport.physical_size())?;
            }
            #[cfg(not(feature = "render-vello-cpu"))]
            let _ = (window, viewport);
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
        #[cfg(feature = "render-vello-cpu")]
        {
            let Some(&surface) = self.surfaces.get(&window_id) else {
                return Ok(());
            };
            let Some((scene, viewport)) = self.engine.prepare_frame(window_id) else {
                return Ok(());
            };
            // 按需将本帧排版首次命中的字体上传到渲染器, 再提交渲染.
            sync_pending_fonts(&self.text, &mut self.renderer)?;

            let frame = Frame::new(scene, None, viewport.scale_factor(), None);
            self.renderer
                .render(RenderTarget::Window(surface), &frame)?;
            self.renderer.present(surface)?;
        }
        #[cfg(not(feature = "render-vello-cpu"))]
        let _ = window_id;

        Ok(())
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
    use opale_scene::Color;

    use super::*;
    use crate::style::{use_theme, use_theme_controller};
    use crate::task::{create_signal_sender, sleep, spawn_local};
    use crate::view::{Styled, rect};

    fn mount_app_window_with_id<V: View>(
        app: &mut App,
        window_id: WindowId,
        builder: impl FnOnce() -> V,
    ) {
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let tree = mount_root_view_with_text(&app.runtime, &patches, &app.text, builder);
        let vp = Viewport::new(PhysicalSize::new(200, 100), 1.0);
        app.window_patches.insert(window_id, patches);
        app.engine.add_window(window_id, tree, vp);
    }

    fn mount_app_window<V: View>(app: &mut App, builder: impl FnOnce() -> V) {
        mount_app_window_with_id(app, INITIAL_WINDOW_ID, builder);
    }

    #[test]
    fn app_theme_changed_follows_system_mode_and_respects_explicit_or_custom_modes() {
        let mut app = App::new().with_theme_mode(ThemeMode::System);
        mount_app_window(&mut app, || {
            let theme = use_theme();
            rect()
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
        assert!(!app.runtime.enter(|| use_theme().with(|t| t.is_dark)));
        assert!(commands.contains(&HostCommand::RequestRedraw(INITIAL_WINDOW_ID)));

        // 2. 切换为显式 ThemeMode::Dark 后, 系统浅色事件不再覆盖主题.
        app.runtime
            .enter(|| use_theme_controller().set_mode(ThemeMode::Dark));
        let _ = app.flush_reactive_patches(INITIAL_WINDOW_ID, &mut commands);
        commands.clear();
        app.on_event(light_event.clone(), &mut commands).unwrap();
        assert!(app.runtime.enter(|| use_theme().with(|t| t.is_dark)));
        assert!(commands.is_empty());

        // 3. 自定义主题也不受系统深/浅色通知覆盖.
        let mut custom = Theme::light();
        custom.colors.primary = Color::from_rgb8(12, 34, 56);
        let mut custom_app = App::new().with_theme(custom);
        mount_app_window(&mut custom_app, || rect().size(20.0, 20.0));
        commands.clear();
        custom_app.on_event(dark_event, &mut commands).unwrap();
        assert_eq!(
            custom_app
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

            rect().size(40.0, 40.0).background(move || {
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
        assert_eq!(app.runtime.enter(|| count.get()), 10);
        assert!(commands.contains(&HostCommand::RequestRedraw(INITIAL_WINDOW_ID)));

        // 3. 跨线程 SignalSender 推送 -> 触发 WakeHandle, 派发 PlatformEvent::Wake 后落盘并重绘.
        commands.clear();
        assert!(tx.send(42));
        assert!(wakes.load(Ordering::SeqCst) >= 1);
        app.on_event(PlatformEvent::Wake, &mut commands).unwrap();
        assert_eq!(app.runtime.enter(|| count.get()), 42);
    }

    #[test]
    fn app_window_agnostic_events_flush_patches_across_all_windows() {
        let mut app = App::new().with_theme_mode(ThemeMode::System);
        let second_win = WindowId::new(2);

        mount_app_window_with_id(&mut app, INITIAL_WINDOW_ID, || {
            let theme = use_theme();
            rect()
                .size(40.0, 40.0)
                .background(move || theme.with(|t| t.colors.surface))
        });
        mount_app_window_with_id(&mut app, second_win, || {
            let theme = use_theme();
            rect()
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
}
