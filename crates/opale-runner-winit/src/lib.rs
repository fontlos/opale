//! The winit runner for Opale.

// 负责平台事件循环与窗口创建.
// runner 只把 winit 的生命周期和原始窗口事件交给 handler; 0.5 再把事件归一化成 core 的 Event.
// handler 和窗口都在 UI 线程, 所以这里不要求 Send.

use std::error::Error;
use std::sync::Arc;

use opale_core::WindowConfig;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
pub use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
pub use winit::window::Window;
use winit::window::WindowId;

/// A handler receiving the runner's lifecycle and raw window events.
///
/// This is the low-level seam. The engine-facing event types and the renderer
/// live above it; 0.5 will replace raw [`WindowEvent`] with core events.
pub trait RunnerHandler {
    /// The window was created or recreated.
    fn resumed(&mut self, window: &Arc<Window>) -> Result<(), Box<dyn Error>>;

    /// A raw window event arrived.
    fn window_event(
        &mut self,
        window: &Arc<Window>,
        event: &WindowEvent,
    ) -> Result<(), Box<dyn Error>>;

    /// The window should draw and present a frame.
    fn redraw(&mut self, window: &Arc<Window>) -> Result<(), Box<dyn Error>>;

    /// The window is going away (for example the app was suspended).
    fn suspended(&mut self) {}
}

/// Run the event loop with the window configuration and no renderer.
pub fn run(config: WindowConfig) -> Result<(), Box<dyn Error>> {
    run_with(config, EmptyHandler)
}

/// Run the event loop with the window configuration and a handler.
pub fn run_with<H: RunnerHandler>(config: WindowConfig, handler: H) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::new()?;
    // 没有事件时等待, 避免忙轮询
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut app = RunnerApp {
        window: None,
        error: None,
        config,
        handler,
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
    fn resumed(&mut self, _window: &Arc<Window>) -> Result<(), Box<dyn Error>> {
        Ok(())
    }

    fn window_event(
        &mut self,
        _window: &Arc<Window>,
        _event: &WindowEvent,
    ) -> Result<(), Box<dyn Error>> {
        Ok(())
    }

    fn redraw(&mut self, _window: &Arc<Window>) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
}

// 运行状态
struct RunnerApp<H> {
    // 窗口句柄
    window: Option<Arc<Window>>,
    // 暂存错误, 交给上层 run 返回
    error: Option<Box<dyn Error>>,
    config: WindowConfig,
    handler: H,
}

impl<H: RunnerHandler> ApplicationHandler for RunnerApp<H> {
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

        if let Err(error) = self.handler.resumed(&window) {
            self.error = Some(error);
            event_loop.exit();
            return;
        }

        window.request_redraw();
        self.window = Some(window);
    }

    // 窗口事件
    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(window) = self.window.clone() else {
            return;
        };

        if let Err(error) = self.handler.window_event(&window, &event) {
            self.error = Some(error);
            event_loop.exit();
            return;
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.handler.redraw(&window) {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    // 挂起时释放窗口句柄, 如后台运行. 通过 resumed 可重新创建窗口
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.handler.suspended();
        self.window = None;
    }
}
