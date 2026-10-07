//! The winit runner for Opale.

// 负责平台事件循环与窗口创建

use opale_core::WindowConfig;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

// 运行事件循环
/// Run the event loop with the window configuration.
pub fn run(config: WindowConfig) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::new()?;
    // 没有事件时等待, 避免忙轮询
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

// 运行状态
struct RunnerApp {
    // 窗口句柄
    window: Option<Window>,
    // 暂存错误, 交给上层 run 返回
    error: Option<winit::error::OsError>,
    config: WindowConfig,
}

impl ApplicationHandler for RunnerApp {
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

        match event_loop.create_window(attributes) {
            Ok(window) => self.window = Some(window),
            Err(error) => {
                // 记录错误, 退出循环, 交给上层 run 返回
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    // 窗口事件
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

    // 挂起时释放窗口句柄, 如后台运行. 通过 resumed 可重新创建窗口
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.window = None;
    }
}
