// 0.4 的最小端到端消费者: 每帧提交一个空 Scene, 只让 CPU 后端清屏并 present.
// 这是临时薄的集成层; 0.5 引入 core 的事件/帧调度后会被真正的 App 循环替换.

use std::error::Error;
use std::sync::Arc;

use opale_render::{Frame, NativeWindow, Renderer, SurfaceId, SurfaceSize};
use opale_render_vello_cpu::CpuRenderer;
use opale_runner_winit::{RunnerHandler, Window, WindowEvent};
use opale_scene::{Color, Scene};

pub(crate) struct ClearHandler {
    renderer: CpuRenderer,
    surface: Option<SurfaceId>,
    clear: Color,
    scale_factor: f64,
}

impl ClearHandler {
    pub(crate) fn new(clear: Color) -> Self {
        Self {
            renderer: CpuRenderer::new(),
            surface: None,
            clear,
            scale_factor: 1.0,
        }
    }
}

impl RunnerHandler for ClearHandler {
    fn resumed(&mut self, window: &Arc<Window>) -> Result<(), Box<dyn Error>> {
        let size = window.inner_size();
        let native: Arc<dyn NativeWindow> = window.clone();
        let surface = self
            .renderer
            .create_surface(native, SurfaceSize::new(size.width, size.height))?;

        self.surface = Some(surface);
        self.scale_factor = window.scale_factor();
        Ok(())
    }

    fn window_event(
        &mut self,
        window: &Arc<Window>,
        event: &WindowEvent,
    ) -> Result<(), Box<dyn Error>> {
        match event {
            WindowEvent::Resized(size) => {
                if let Some(surface) = self.surface {
                    self.renderer
                        .resize(surface, SurfaceSize::new(size.width, size.height))?;
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_factor = *scale_factor;
                window.request_redraw();
            }
            _ => {}
        }

        Ok(())
    }

    fn redraw(&mut self, _window: &Arc<Window>) -> Result<(), Box<dyn Error>> {
        let Some(surface) = self.surface else {
            return Ok(());
        };

        // 空 Scene 只触发 clear; 0.6 起这里会换成 core 生成的 Scene.
        let scene = Scene::new();
        let frame = Frame::new(&scene, None, self.scale_factor, Some(self.clear));
        self.renderer.render(surface, &frame)?;
        self.renderer.present(surface)?;
        Ok(())
    }

    fn suspended(&mut self) {
        self.surface = None;
    }
}
