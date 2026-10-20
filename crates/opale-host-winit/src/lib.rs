//! The winit host adapter for Opale.
//!
//! This crate bridges `winit` and [`opale_platform`] exclusively: it translates
//! OS events into [`PlatformEvent`] values, executes [`HostCommand`] outputs,
//! and exposes native windows as [`Arc<dyn NativeWindow>`] without leaking any
//! `winit` types to upper layers.

use std::collections::HashMap;
use std::error::Error;
use std::sync::Arc;
use std::time::Instant;

use opale_platform::{
    HostCommand, NativeWindow, PhysicalSize, PlatformEvent, TimerId, Viewport, WakeBackend,
    WakeHandle, WindowDescriptor, WindowId,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::Window;

mod event;
use event::{WindowInputState, map_cursor, map_window_event};

/// Default identifier assigned to the initial window created on startup.
pub const INITIAL_WINDOW_ID: WindowId = WindowId::new(1);

/// Application callbacks invoked by the winit host.
///
/// All methods execute on the UI thread and communicate purely through
/// `opale-platform` types.
pub trait HostHandler {
    /// Called once before the event loop starts, supplying a cross-thread wake handle.
    fn on_ready(&mut self, _wake: WakeHandle) {}

    /// Called after a native OS window has been created and is ready for surface creation.
    fn on_window_surface_created(
        &mut self,
        window_id: WindowId,
        window: Arc<dyn NativeWindow>,
        viewport: Viewport,
    ) -> Result<(), Box<dyn Error>>;

    /// Called before a native OS window is dropped (e.g. close or app suspension).
    fn on_window_surface_destroyed(&mut self, window_id: WindowId);

    /// Deliver a normalized platform event and collect commands for the host to execute.
    fn on_event(
        &mut self,
        event: PlatformEvent,
        commands: &mut Vec<HostCommand>,
    ) -> Result<(), Box<dyn Error>>;

    /// Render and present a frame for `window_id`.
    fn on_redraw(&mut self, window_id: WindowId, viewport: Viewport) -> Result<(), Box<dyn Error>>;
}

/// Run the winit event loop with an initial window descriptor and a [`HostHandler`].
pub fn run_with<H: HostHandler>(
    initial_window: WindowDescriptor,
    mut handler: H,
) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    // 没有活跃定时器时阻塞等待事件, 避免空转耗电.
    event_loop.set_control_flow(ControlFlow::Wait);

    let wake = WakeHandle::new(WinitWakeBackend {
        proxy: event_loop.create_proxy(),
    });
    handler.on_ready(wake);

    let mut host = WinitHost {
        initial_window,
        handler,
        windows: HashMap::new(),
        winit_to_opale: HashMap::new(),
        timers: HashMap::new(),
        commands: Vec::new(),
        error: None,
    };

    event_loop.run_app(&mut host)?;

    if let Some(error) = host.error {
        return Err(error);
    }

    Ok(())
}

struct WindowEntry {
    window: Arc<Window>,
    input: WindowInputState,
}

struct WinitHost<H> {
    initial_window: WindowDescriptor,
    handler: H,
    windows: HashMap<WindowId, WindowEntry>,
    winit_to_opale: HashMap<winit::window::WindowId, WindowId>,
    timers: HashMap<TimerId, Instant>,
    commands: Vec<HostCommand>,
    error: Option<Box<dyn Error>>,
}

impl<H: HostHandler> WinitHost<H> {
    fn open_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        descriptor: &WindowDescriptor,
    ) -> Result<(), Box<dyn Error>> {
        if self.windows.contains_key(&id) {
            return Ok(());
        }

        let size = descriptor.size();
        let mut attributes = Window::default_attributes()
            .with_title(descriptor.title())
            .with_inner_size(LogicalSize::new(size.width.max(1.0), size.height.max(1.0)))
            .with_resizable(descriptor.resizable())
            .with_decorations(descriptor.decorations())
            .with_transparent(descriptor.transparent())
            .with_visible(descriptor.visible());

        if let Some(min) = descriptor.min_size() {
            attributes = attributes
                .with_min_inner_size(LogicalSize::new(min.width.max(1.0), min.height.max(1.0)));
        }
        if let Some(max) = descriptor.max_size() {
            attributes = attributes
                .with_max_inner_size(LogicalSize::new(max.width.max(1.0), max.height.max(1.0)));
        }

        let window = Arc::new(event_loop.create_window(attributes)?);
        let physical = window.inner_size();
        let viewport = Viewport::new(
            PhysicalSize::new(physical.width, physical.height),
            window.scale_factor(),
        );
        let native: Arc<dyn NativeWindow> = window.clone();

        self.handler
            .on_window_surface_created(id, native, viewport)?;

        let winit_id = window.id();
        window.request_redraw();

        self.winit_to_opale.insert(winit_id, id);
        self.windows.insert(
            id,
            WindowEntry {
                window,
                input: WindowInputState::new(viewport),
            },
        );

        self.dispatch_event(
            event_loop,
            PlatformEvent::WindowCreated {
                window: id,
                viewport,
            },
        );

        Ok(())
    }

    fn close_window(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        if let Some(entry) = self.windows.remove(&id) {
            self.winit_to_opale.remove(&entry.window.id());
            // 先通知释放渲染 surface, 再允许 OS 窗口被 drop.
            self.handler.on_window_surface_destroyed(id);
            drop(entry);
            self.dispatch_event(event_loop, PlatformEvent::WindowClosed { window: id });
        }
    }

    fn dispatch_event(&mut self, event_loop: &ActiveEventLoop, event: PlatformEvent) {
        self.commands.clear();
        if let Err(error) = self.handler.on_event(event, &mut self.commands) {
            self.fail(event_loop, error);
            return;
        }
        self.execute_commands(event_loop);
    }

    fn execute_commands(&mut self, event_loop: &ActiveEventLoop) {
        // 取出本批命令, 避免命令执行期间再派发事件引发借用冲突.
        let commands = std::mem::take(&mut self.commands);
        for command in commands {
            match command {
                HostCommand::RequestRedraw(id) => {
                    if let Some(entry) = self.windows.get(&id) {
                        entry.window.request_redraw();
                    }
                }
                HostCommand::SetCursor { window, cursor } => {
                    if let Some(entry) = self.windows.get(&window) {
                        entry.window.set_cursor(map_cursor(cursor));
                    }
                }
                HostCommand::SetTitle { window, title } => {
                    if let Some(entry) = self.windows.get(&window) {
                        entry.window.set_title(&title);
                    }
                }
                HostCommand::SetImeAllowed { window, allowed } => {
                    if let Some(entry) = self.windows.get(&window) {
                        entry.window.set_ime_allowed(allowed);
                    }
                }
                HostCommand::SetImeArea { window, area } => {
                    if let Some(entry) = self.windows.get(&window) {
                        entry.window.set_ime_cursor_area(
                            LogicalPosition::new(area.x0, area.y0),
                            LogicalSize::new(area.width().max(1.0), area.height().max(1.0)),
                        );
                    }
                }
                HostCommand::OpenWindow { window, descriptor } => {
                    if let Err(error) = self.open_window(event_loop, window, &descriptor) {
                        self.fail(event_loop, error);
                        return;
                    }
                }
                HostCommand::CloseWindow(id) => {
                    self.close_window(event_loop, id);
                }
                HostCommand::ScheduleTimer { id, after } => {
                    self.timers.insert(id, Instant::now() + after);
                }
                HostCommand::CancelTimer(id) => {
                    self.timers.remove(&id);
                }
                HostCommand::ExitApp => {
                    event_loop.exit();
                    return;
                }
                _ => {}
            }
        }
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Box<dyn Error>) {
        if self.error.is_none() {
            self.error = Some(error);
        }
        event_loop.exit();
    }
}

impl<H: HostHandler> ApplicationHandler<UserEvent> for WinitHost<H> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.dispatch_event(event_loop, PlatformEvent::Resumed);
        if self.error.is_some() {
            return;
        }

        if self.windows.is_empty() {
            let descriptor = self.initial_window.clone();
            if let Err(error) = self.open_window(event_loop, INITIAL_WINDOW_ID, &descriptor) {
                self.fail(event_loop, error);
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        winit_window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let Some(&window_id) = self.winit_to_opale.get(&winit_window_id) else {
            return;
        };

        let mapped = {
            let Some(entry) = self.windows.get_mut(&window_id) else {
                return;
            };
            map_window_event(window_id, &event, &mut entry.input)
        };

        let is_redraw = matches!(event, WindowEvent::RedrawRequested);

        if let Some(platform_event) = mapped {
            self.dispatch_event(event_loop, platform_event);
            if self.error.is_some() {
                return;
            }
        }

        if is_redraw && let Some(entry) = self.windows.get(&window_id) {
            let viewport = entry.input.viewport;
            if let Err(error) = self.handler.on_redraw(window_id, viewport) {
                self.fail(event_loop, error);
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wake => self.dispatch_event(event_loop, PlatformEvent::Wake),
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let expired: Vec<TimerId> = self
            .timers
            .iter()
            .filter_map(|(&id, &deadline)| (deadline <= now).then_some(id))
            .collect();

        for id in expired {
            self.timers.remove(&id);
            self.dispatch_event(event_loop, PlatformEvent::TimerFired(id));
            if self.error.is_some() {
                return;
            }
        }

        if let Some(&next_deadline) = self.timers.values().min() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(next_deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        // 挂起时先销毁全部渲染 surface 再释放窗口句柄, 兼容 Android/iOS 生命周期.
        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        for id in ids {
            self.handler.on_window_surface_destroyed(id);
        }
        self.windows.clear();
        self.winit_to_opale.clear();
        self.dispatch_event(event_loop, PlatformEvent::Suspended);
    }
}

#[derive(Clone, Copy, Debug)]
enum UserEvent {
    Wake,
}

#[derive(Clone)]
struct WinitWakeBackend {
    proxy: EventLoopProxy<UserEvent>,
}

impl WakeBackend for WinitWakeBackend {
    fn wake(&self) {
        // 事件循环退出后发送失败属于正常关闭路径, 直接忽略.
        let _ = self.proxy.send_event(UserEvent::Wake);
    }
}
