//! The application driver: window, tree and renderer composition.

use std::error::Error;
use std::sync::Arc;

use opale_core::{Event, EventResponse, Tree, Widget, WindowConfig, WindowContext};
use opale_runner_winit::{RunnerHandler, Window};

#[cfg(feature = "render-vello-cpu")]
use opale_core::Scene;

#[cfg(feature = "render-vello-cpu")]
use opale_render::{Frame, NativeWindow, Renderer, SurfaceId, SurfaceSize};
#[cfg(feature = "render-vello-cpu")]
use opale_render_vello_cpu::CpuRenderer;

/// The application entry point.
///
/// `App` owns the window configuration, the root widget and, for the CPU
/// backend, the renderer. Call [`run`](App::run) to start the event loop.
pub struct App {
    window: WindowConfig,
    root: Option<Box<dyn Widget>>,
    tree: Option<Tree>,
    #[cfg(feature = "render-vello-cpu")]
    renderer: CpuRenderer,
    #[cfg(feature = "render-vello-cpu")]
    surface: Option<SurfaceId>,
}

impl App {
    /// Create a new application with a default window.
    pub fn new() -> Self {
        Self {
            window: WindowConfig::default(),
            root: None,
            tree: None,
            #[cfg(feature = "render-vello-cpu")]
            renderer: CpuRenderer::new(),
            #[cfg(feature = "render-vello-cpu")]
            surface: None,
        }
    }

    /// Replace the window configuration.
    pub fn with_window(mut self, window: WindowConfig) -> Self {
        self.window = window;
        self
    }

    /// Run the event loop with `root` as the root widget.
    pub fn run<W: Widget + 'static>(mut self, root: W) -> Result<(), Box<dyn Error>> {
        self.root = Some(Box::new(root));
        let window = self.window.clone();
        opale_runner_winit::run_with(window, self)
    }

    /// Run the event loop with a prebuilt tree.
    ///
    /// Use this when the UI has more than one node; [`Tree::add_child`] builds
    /// the hierarchy before the window is created.
    pub fn run_tree(mut self, tree: Tree) -> Result<(), Box<dyn Error>> {
        self.tree = Some(tree);
        let window = self.window.clone();
        opale_runner_winit::run_with(window, self)
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl RunnerHandler for App {
    fn resumed(
        &mut self,
        window: &Arc<Window>,
        _context: &WindowContext,
    ) -> Result<(), Box<dyn Error>> {
        // 根节点只创建一次; runner 在 Android 上可能重复 resumed.
        if self.tree.is_none()
            && let Some(root) = self.root.take()
        {
            self.tree = Some(Tree::from_boxed(root));
        }

        #[cfg(feature = "render-vello-cpu")]
        {
            if let Some(previous) = self.surface.take() {
                self.renderer.destroy_surface(previous);
            }
            let size = window.inner_size();
            let native: Arc<dyn NativeWindow> = window.clone();
            self.surface = Some(
                self.renderer
                    .create_surface(native, SurfaceSize::new(size.width, size.height))?,
            );
        }
        #[cfg(not(feature = "render-vello-cpu"))]
        let _ = window;

        Ok(())
    }

    fn event(
        &mut self,
        context: &WindowContext,
        event: Event,
    ) -> Result<EventResponse, Box<dyn Error>> {
        let mut response = if let Some(tree) = self.tree.as_mut() {
            tree.event(context.viewport(), context.notifier(), &event)
        } else {
            EventResponse::ignored()
        };

        match event {
            Event::Resized(size) => {
                #[cfg(feature = "render-vello-cpu")]
                if let Some(surface) = self.surface {
                    self.renderer
                        .resize(surface, SurfaceSize::new(size.width(), size.height()))?;
                }
                #[cfg(not(feature = "render-vello-cpu"))]
                let _ = size;
                // resize 后必须重绘; 事件本身不需要组件再处理.
                response = EventResponse::redraw();
            }
            Event::ScaleFactorChanged { .. } => {
                response = EventResponse::redraw();
            }
            _ => {}
        }

        Ok(response)
    }

    fn redraw(&mut self, context: &WindowContext) -> Result<(), Box<dyn Error>> {
        #[cfg(feature = "render-vello-cpu")]
        {
            let Some(surface) = self.surface else {
                return Ok(());
            };
            let Some(tree) = self.tree.as_mut() else {
                return Ok(());
            };

            let viewport = context.viewport();
            tree.layout(viewport);

            let mut scene = Scene::new();
            tree.paint(&mut scene);

            let frame = Frame::new(&scene, None, viewport.scale_factor(), None);
            self.renderer.render(surface, &frame)?;
            self.renderer.present(surface)?;
        }
        #[cfg(not(feature = "render-vello-cpu"))]
        let _ = context;

        Ok(())
    }

    fn suspended(&mut self) {
        #[cfg(feature = "render-vello-cpu")]
        if let Some(surface) = self.surface.take() {
            self.renderer.destroy_surface(surface);
        }
    }
}
