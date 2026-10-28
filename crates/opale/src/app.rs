//! The application driver: host, headless engine, and renderer composition.

#[cfg(feature = "render-vello-cpu")]
use std::collections::HashMap;
use std::error::Error;
use std::sync::Arc;

use opale_core::{Engine, UiTree, Widget};
use opale_host_winit::{HostHandler, INITIAL_WINDOW_ID};
use opale_platform::{
    HostCommand, NativeWindow, PlatformEvent, Viewport, WakeHandle, WindowDescriptor, WindowId,
};

#[cfg(feature = "render-vello-cpu")]
use opale_render::{Frame, RenderTarget, Renderer, SurfaceId, SurfaceSize};
#[cfg(feature = "render-vello-cpu")]
use opale_render_vello_cpu::CpuRenderer;

/// The application entry point.
///
/// `App` is the composition root wiring the platform host, the multi-window
/// headless [`Engine`], and the rendering backend. Call [`run`](App::run) or
/// [`run_tree`](App::run_tree) to start the event loop.
pub struct App {
    window: WindowDescriptor,
    initial_tree: Option<UiTree>,
    engine: Engine,
    wake: Option<WakeHandle>,
    #[cfg(feature = "render-vello-cpu")]
    renderer: CpuRenderer,
    #[cfg(feature = "render-vello-cpu")]
    surfaces: HashMap<WindowId, SurfaceId>,
}

impl App {
    /// Create a new application with a default window descriptor.
    pub fn new() -> Self {
        Self {
            window: WindowDescriptor::default(),
            initial_tree: None,
            engine: Engine::new(),
            wake: None,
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

    /// Run the event loop with `root` as the initial window's root widget.
    pub fn run<W: Widget + 'static>(self, root: W) -> Result<(), Box<dyn Error>> {
        self.run_tree(UiTree::new(root))
    }

    /// Run the event loop with a prebuilt [`UiTree`] for the initial window.
    pub fn run_tree(mut self, tree: UiTree) -> Result<(), Box<dyn Error>> {
        self.initial_tree = Some(tree);
        let descriptor = self.window.clone();
        opale_host_winit::run_with(descriptor, self)
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl HostHandler for App {
    fn on_ready(&mut self, wake: WakeHandle) {
        self.wake = Some(wake);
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
            let size = viewport.physical_size();
            let surface_id = self
                .renderer
                .create_surface(window, SurfaceSize::new(size.width(), size.height()))?;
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
                let size = viewport.physical_size();
                self.renderer
                    .resize_surface(surface, SurfaceSize::new(size.width(), size.height()))?;
            }
            #[cfg(not(feature = "render-vello-cpu"))]
            let _ = (window, viewport);
        }

        self.engine.handle_event(&event, commands);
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
