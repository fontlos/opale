//! The winit runner for Opale.
//!
//! This crate owns the platform event loop and window creation.

use opale_core::WindowConfig;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

/// Run the event loop with the window configuration.
pub fn run(config: WindowConfig) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut app = RunnerApp {
        window: None,
        error: None,
        config,
    };
    event_loop.run_app(&mut app)?;

    if let Some(error) = app.error {
        return Err(error.into());
    }

    Ok(())
}

struct RunnerApp {
    window: Option<Window>,
    error: Option<winit::error::OsError>,
    config: WindowConfig,
}

impl ApplicationHandler for RunnerApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // 窗口只创建一次; Android 上 resumed 可能重复触发
        if self.window.is_some() {
            return;
        }

        let size = self.config.size();
        let attributes = Window::default_attributes()
            .with_title(self.config.title())
            .with_inner_size(LogicalSize::new(size.width.max(1.0), size.height.max(1.0)))
            .with_resizable(self.config.resizable());

        match event_loop.create_window(attributes) {
            Ok(window) => self.window = Some(window),
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        if let WindowEvent::CloseRequested = event {
            event_loop.exit();
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // 平台要求销毁窗口时释放句柄; resumed 会重新创建
        self.window = None;
    }
}
