//! The application driver: host, tree, and renderer composition.

use std::error::Error;
use std::sync::Arc;

use opale_core::{UiTree, Widget};
use opale_host_winit::HostHandler;
use opale_platform::{
    HostCommand, NativeWindow, PlatformEvent, Viewport, WakeHandle, WindowDescriptor, WindowId,
};

#[cfg(feature = "render-vello-cpu")]
use opale_core::Scene;

#[cfg(feature = "render-vello-cpu")]
use opale_render::{Frame, RenderTarget, Renderer, SurfaceId, SurfaceSize};
#[cfg(feature = "render-vello-cpu")]
use opale_render_vello_cpu::CpuRenderer;

/// The application entry point.
///
/// `App` is the composition root wiring the platform host, the retained UI tree,
/// and the rendering backend. Call [`run`](App::run) or [`run_tree`](App::run_tree)
/// to start the event loop.
pub struct App {
    window: WindowDescriptor,
    tree: Option<UiTree>,
    viewport: Option<Viewport>,
    wake: Option<WakeHandle>,
    #[cfg(feature = "render-vello-cpu")]
    renderer: CpuRenderer,
    #[cfg(feature = "render-vello-cpu")]
    surface: Option<SurfaceId>,
}

impl App {
    /// Create a new application with a default window descriptor.
    pub fn new() -> Self {
        Self {
            window: WindowDescriptor::default(),
            tree: None,
            viewport: None,
            wake: None,
            #[cfg(feature = "render-vello-cpu")]
            renderer: CpuRenderer::new(),
            #[cfg(feature = "render-vello-cpu")]
            surface: None,
        }
    }

    /// Replace the initial window descriptor.
    pub fn with_window(mut self, window: WindowDescriptor) -> Self {
        self.window = window;
        self
    }

    /// Run the event loop with `root` as the root widget.
    pub fn run<W: Widget + 'static>(mut self, root: W) -> Result<(), Box<dyn Error>> {
        self.tree = Some(UiTree::new(root));
        let descriptor = self.window.clone();
        opale_host_winit::run_with(descriptor, self)
    }

    /// Run the event loop with a prebuilt [`UiTree`].
    pub fn run_tree(mut self, tree: UiTree) -> Result<(), Box<dyn Error>> {
        self.tree = Some(tree);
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
        _window_id: WindowId,
        window: Arc<dyn NativeWindow>,
        viewport: Viewport,
    ) -> Result<(), Box<dyn Error>> {
        self.viewport = Some(viewport);

        #[cfg(feature = "render-vello-cpu")]
        {
            if let Some(previous) = self.surface.take() {
                self.renderer.destroy_surface(previous);
            }
            let size = viewport.physical_size();
            self.surface = Some(
                self.renderer
                    .create_surface(window, SurfaceSize::new(size.width(), size.height()))?,
            );
        }
        #[cfg(not(feature = "render-vello-cpu"))]
        let _ = window;

        Ok(())
    }

    fn on_window_surface_destroyed(&mut self, _window_id: WindowId) {
        self.viewport = None;
        #[cfg(feature = "render-vello-cpu")]
        if let Some(surface) = self.surface.take() {
            self.renderer.destroy_surface(surface);
        }
    }

    fn on_event(
        &mut self,
        event: PlatformEvent,
        commands: &mut Vec<HostCommand>,
    ) -> Result<(), Box<dyn Error>> {
        match &event {
            PlatformEvent::WindowCreated { viewport, .. }
            | PlatformEvent::WindowResized { viewport, .. }
            | PlatformEvent::WindowScaleChanged { viewport, .. } => {
                self.viewport = Some(*viewport);
            }
            _ => {}
        }

        if let (Some(tree), Some(viewport), Some(window_id)) =
            (self.tree.as_mut(), self.viewport, event.window_id())
        {
            tree.dispatch_event(window_id, viewport, &event, commands);
        }

        match event {
            PlatformEvent::WindowResized { window, viewport } => {
                #[cfg(feature = "render-vello-cpu")]
                if let Some(surface) = self.surface {
                    let size = viewport.physical_size();
                    self.renderer
                        .resize_surface(surface, SurfaceSize::new(size.width(), size.height()))?;
                }
                #[cfg(not(feature = "render-vello-cpu"))]
                let _ = viewport;
                commands.push(HostCommand::RequestRedraw(window));
            }
            PlatformEvent::WindowScaleChanged { window, .. } => {
                commands.push(HostCommand::RequestRedraw(window));
            }
            PlatformEvent::WindowCloseRequested { .. } => {
                commands.push(HostCommand::ExitApp);
            }
            _ => {}
        }

        Ok(())
    }

    fn on_redraw(
        &mut self,
        _window_id: WindowId,
        viewport: Viewport,
    ) -> Result<(), Box<dyn Error>> {
        self.viewport = Some(viewport);

        #[cfg(feature = "render-vello-cpu")]
        {
            let Some(surface) = self.surface else {
                return Ok(());
            };
            let Some(tree) = self.tree.as_mut() else {
                return Ok(());
            };

            tree.layout(viewport);

            let mut scene = Scene::new();
            tree.paint(&mut scene);

            let frame = Frame::new(&scene, None, viewport.scale_factor(), None);
            self.renderer
                .render(RenderTarget::Window(surface), &frame)?;
            self.renderer.present(surface)?;
        }

        Ok(())
    }
}
