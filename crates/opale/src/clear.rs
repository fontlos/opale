// 0.4 的最小端到端消费者: 每帧提交一个空 Scene, 只让 CPU 后端清屏并 present.
// TODO(T3, 0.6): 替换为 Clear widget + App::run(root).
// 这是临时薄的集成层; 0.6 引入 core 的树/布局后会被真正的 App 循环替换.

use std::error::Error;
use std::sync::Arc;

use opale_core::{Event, EventResponse, WindowContext};
use opale_render::{Frame, NativeWindow, Renderer, SurfaceId, SurfaceSize};
use opale_render_vello_cpu::CpuRenderer;
use opale_runner_winit::{RunnerHandler, Window};
use opale_scene::{Color, Scene};

pub(crate) struct ClearHandler {
    renderer: CpuRenderer,
    surface: Option<SurfaceId>,
    clear: Color,
}

impl ClearHandler {
    pub(crate) fn new(clear: Color) -> Self {
        Self {
            renderer: CpuRenderer::new(),
            surface: None,
            clear,
        }
    }
}

impl RunnerHandler for ClearHandler {
    fn resumed(
        &mut self,
        window: &Arc<Window>,
        _context: &WindowContext,
    ) -> Result<(), Box<dyn Error>> {
        let size = window.inner_size();
        let native: Arc<dyn NativeWindow> = window.clone();
        let surface = self
            .renderer
            .create_surface(native, SurfaceSize::new(size.width, size.height))?;

        self.surface = Some(surface);
        Ok(())
    }

    fn event(
        &mut self,
        _context: &WindowContext,
        event: Event,
    ) -> Result<EventResponse, Box<dyn Error>> {
        match event {
            Event::Resized(size) => {
                if let Some(surface) = self.surface {
                    self.renderer
                        .resize(surface, SurfaceSize::new(size.width(), size.height()))?;
                }
                Ok(EventResponse::redraw())
            }
            Event::ScaleFactorChanged { .. } => Ok(EventResponse::redraw()),
            _ => Ok(EventResponse::ignored()),
        }
    }

    fn redraw(&mut self, context: &WindowContext) -> Result<(), Box<dyn Error>> {
        let Some(surface) = self.surface else {
            return Ok(());
        };

        // 空 Scene 只触发 clear; 0.6 起这里会换成 core 生成的 Scene.
        let scene = Scene::new();
        let frame = Frame::new(
            &scene,
            None,
            context.viewport().scale_factor(),
            Some(self.clear),
        );
        self.renderer.render(surface, &frame)?;
        self.renderer.present(surface)?;
        Ok(())
    }

    fn suspended(&mut self) {
        self.surface = None;
    }
}
