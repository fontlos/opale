//! The winit runner for Opale.
//!
//! The runner owns the platform event loop, creates the native window and
//! normalizes platform events into [`opale_core::Event`] values. The handler
//! still receives the native window on `resumed`, because the renderer needs a
//! `raw-window-handle` handle to create its surface.

// 负责平台事件循环与窗口创建.
// 事件在这里归一化成 core 的 Event; 窗口句柄只在 resumed 时交给上层.
// handler 和窗口都在 UI 线程, 所以这里不要求 Send.

use std::error::Error;
use std::sync::Arc;

use opale_core::{
    Event, EventResponse, Modifiers, Notifier, NotifierBackend, PhysicalSize, Viewport,
    WindowConfig, WindowContext, WindowId,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
pub use winit::window::Window;

mod event;
use event::{map_event, map_modifiers};

// TODO(T1): RunnerHandler 仍是 winit 专用回调, 不是可移植 runner 抽象.
// 第二个 runner 出现时再抽 `Runner` + `AppHandler`; 现在 App 已接管树/渲染器.
/// A handler receiving normalized events and lifecycle callbacks.
///
/// The native window is passed to [`resumed`](RunnerHandler::resumed) so the
/// renderer can create a surface; all input events use core types.
pub trait RunnerHandler {
    /// The window was created or recreated.
    fn resumed(
        &mut self,
        window: &Arc<Window>,
        context: &WindowContext,
    ) -> Result<(), Box<dyn Error>>;

    /// A normalized event arrived.
    fn event(
        &mut self,
        context: &WindowContext,
        event: Event,
    ) -> Result<EventResponse, Box<dyn Error>>;

    /// The window should draw and present a frame.
    fn redraw(&mut self, context: &WindowContext) -> Result<(), Box<dyn Error>>;

    /// The window is going away (for example the app was suspended).
    fn suspended(&mut self) {}
}

/// Run the event loop with the window configuration and no renderer.
pub fn run(config: WindowConfig) -> Result<(), Box<dyn Error>> {
    run_with(config, EmptyHandler)
}

/// Run the event loop with the window configuration and a handler.
pub fn run_with<H: RunnerHandler>(config: WindowConfig, handler: H) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    // 没有事件时等待, 避免忙轮询
    event_loop.set_control_flow(ControlFlow::Wait);

    let notifier = Notifier::new(WinitNotifier {
        proxy: event_loop.create_proxy(),
    });
    let mut app = RunnerApp {
        window: None,
        context: None,
        notifier,
        error: None,
        config,
        handler,
        modifiers: Modifiers::default(),
    };
    event_loop.run_app(&mut app)?;

    if let Some(error) = app.error {
        return Err(error);
    }

    Ok(())
}

// 空 handler: 0.0 的纯窗口路径, 不渲染.
struct EmptyHandler;

impl RunnerHandler for EmptyHandler {
    fn resumed(
        &mut self,
        _window: &Arc<Window>,
        _context: &WindowContext,
    ) -> Result<(), Box<dyn Error>> {
        Ok(())
    }

    fn event(
        &mut self,
        _context: &WindowContext,
        _event: Event,
    ) -> Result<EventResponse, Box<dyn Error>> {
        Ok(EventResponse::ignored())
    }

    fn redraw(&mut self, _context: &WindowContext) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
}

// 运行状态
struct RunnerApp<H> {
    // 窗口句柄
    window: Option<Arc<Window>>,
    // 窗口上下文; suspended 时释放
    context: Option<WindowContext>,
    // 跨线程唤醒
    notifier: Notifier,
    // 暂存错误, 交给上层 run 返回
    error: Option<Box<dyn Error>>,
    config: WindowConfig,
    handler: H,
    // 当前按下的修饰键, 键盘事件需要带上
    modifiers: Modifiers,
}

impl<H: RunnerHandler> ApplicationHandler<UserEvent> for RunnerApp<H> {
    // 应用进入可运行状态
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // 窗口只创建一次, Android 上 resumed 可能重复触发
        if self.window.is_some() {
            return;
        }

        // 设置窗口属性
        let size = self.config.size();
        let attributes = Window::default_attributes()
            .with_title(self.config.title())
            // 设置逻辑尺寸, 约束非法值, 若 core 中的 config 小于 1, 则约束到 1
            .with_inner_size(LogicalSize::new(size.width.max(1.0), size.height.max(1.0)))
            .with_resizable(self.config.resizable());

        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.error = Some(error.into());
                event_loop.exit();
                return;
            }
        };

        let viewport = Viewport::new(
            PhysicalSize::new(window.inner_size().width, window.inner_size().height),
            window.scale_factor(),
        );
        // TODO(T2, 多窗口): 当前单窗口固定 id; 多窗口时由 runner 分配.
        let context = WindowContext::new(WindowId::new(0), viewport, self.notifier.clone());

        if let Err(error) = self.handler.resumed(&window, &context) {
            self.error = Some(error);
            event_loop.exit();
            return;
        }

        window.request_redraw();
        self.context = Some(context);
        self.window = Some(window);
    }

    // 窗口事件
    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let (Some(window), Some(context)) = (self.window.as_ref(), self.context.as_mut()) else {
            return;
        };

        // 先更新 viewport, 再让 handler 看到事件
        match &event {
            WindowEvent::Resized(size) => context.set_viewport(Viewport::new(
                PhysicalSize::new(size.width, size.height),
                context.viewport().scale_factor(),
            )),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                context.set_viewport(Viewport::new(context.viewport().size(), *scale_factor));
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = map_modifiers(modifiers.state());
            }
            _ => {}
        }

        if let Some(event) = map_event(&event, context.viewport().scale_factor(), self.modifiers) {
            match self.handler.event(context, event) {
                Ok(response) => {
                    if response.is_redraw_requested() {
                        window.request_redraw();
                    }
                }
                Err(error) => {
                    self.error = Some(error);
                    event_loop.exit();
                    return;
                }
            }
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.handler.redraw(context) {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    // 跨线程唤醒
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::RequestRedraw => {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
        }
    }

    // 挂起时释放窗口句柄, 如后台运行. 通过 resumed 可重新创建窗口
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.handler.suspended();
        self.context = None;
        self.window = None;
    }
}

// 事件循环的自定义用户事件
#[derive(Clone, Copy, Debug)]
enum UserEvent {
    RequestRedraw,
}

// 把 core 的 Notifier 适配到 winit 的 proxy
#[derive(Clone)]
struct WinitNotifier {
    proxy: EventLoopProxy<UserEvent>,
}

impl NotifierBackend for WinitNotifier {
    fn request_redraw(&self) {
        // 事件循环已关闭时无法唤醒, 忽略即可
        let _ = self.proxy.send_event(UserEvent::RequestRedraw);
    }
}
