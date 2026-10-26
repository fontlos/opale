//! The application driver: host, tree, and renderer composition.

use std::error::Error;
use std::sync::Arc;

use opale_core::{
    ElementState as CoreElementState, Event as CoreEvent, Key as CoreKey,
    Modifiers as CoreModifiers, NamedKey as CoreNamedKey, Notifier, NotifierBackend,
    PhysicalSize as CorePhysicalSize, PointerButton as CorePointerButton, UiTree,
    Viewport as CoreViewport, WheelDelta as CoreWheelDelta, Widget, WindowConfig,
};
use opale_host_winit::HostHandler;
use opale_platform::{
    ElementState, HostCommand, LogicalKey, Modifiers, NamedKey, NativeWindow, PlatformEvent,
    PointerButton, ScrollDelta, Viewport, WakeHandle, WindowDescriptor, WindowId,
};

#[cfg(feature = "render-vello-cpu")]
use opale_core::Scene;

#[cfg(feature = "render-vello-cpu")]
use opale_render::{Frame, RenderTarget, Renderer, SurfaceId, SurfaceSize};
#[cfg(feature = "render-vello-cpu")]
use opale_render_vello_cpu::CpuRenderer;

// TODO(Batch 6/7): opale-core 重构为直接消费 opale-platform 并支持多窗口后,
// 移除此处的临时事件桥接与单窗口状态字段.
/// The application entry point.
///
/// `App` is the composition root wiring the platform host, the widget tree,
/// and the rendering backend. Call [`run`](App::run) to start the event loop.
pub struct App {
    window: WindowConfig,
    tree: Option<UiTree>,
    viewport: Option<Viewport>,
    wake: Option<WakeHandle>,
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
            tree: None,
            viewport: None,
            wake: None,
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
        self.tree = Some(UiTree::new(root));
        let descriptor = to_window_descriptor(&self.window);
        opale_host_winit::run_with(descriptor, self)
    }

    /// Run the event loop with a prebuilt tree.
    ///
    /// Use this when the UI has more than one node; [`UiTree::add_child`] builds
    /// the hierarchy before the window is created.
    pub fn run_tree(mut self, tree: UiTree) -> Result<(), Box<dyn Error>> {
        self.tree = Some(tree);
        let descriptor = to_window_descriptor(&self.window);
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

        if let (Some(tree), Some(viewport), Some(core_event)) = (
            self.tree.as_mut(),
            self.viewport,
            bridge_platform_event(&event),
        ) {
            let notifier = self.wake.clone().map_or_else(
                || Notifier::new(NoopNotifier),
                |wake| Notifier::new(WakeNotifier(wake)),
            );
            let response = tree.event(to_core_viewport(viewport), &notifier, &core_event);
            if response.is_redraw_requested()
                && let Some(window) = event.window_id()
            {
                commands.push(HostCommand::RequestRedraw(window));
            }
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

            tree.layout(to_core_viewport(viewport));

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

fn to_window_descriptor(config: &WindowConfig) -> WindowDescriptor {
    let size = config.size();
    WindowDescriptor::new()
        .with_title(config.title())
        .with_size(size.width, size.height)
        .with_resizable(config.resizable())
}

fn to_core_viewport(viewport: Viewport) -> CoreViewport {
    let size = viewport.physical_size();
    CoreViewport::new(
        CorePhysicalSize::new(size.width(), size.height()),
        viewport.scale_factor(),
    )
}

struct WakeNotifier(WakeHandle);

impl NotifierBackend for WakeNotifier {
    fn request_redraw(&self) {
        self.0.wake();
    }
}

struct NoopNotifier;

impl NotifierBackend for NoopNotifier {
    fn request_redraw(&self) {}
}

// TODO(Batch 6): opale-core 重构为直接消费 PlatformEvent 后删除此临时转换函数.
fn bridge_platform_event(event: &PlatformEvent) -> Option<CoreEvent> {
    match event {
        PlatformEvent::WindowResized { viewport, .. } => {
            let size = viewport.physical_size();
            Some(CoreEvent::Resized(CorePhysicalSize::new(
                size.width(),
                size.height(),
            )))
        }
        PlatformEvent::WindowScaleChanged { viewport, .. } => Some(CoreEvent::ScaleFactorChanged {
            scale_factor: viewport.scale_factor(),
        }),
        PlatformEvent::WindowCloseRequested { .. } => Some(CoreEvent::CloseRequested),
        PlatformEvent::WindowFocused { focused, .. } => Some(CoreEvent::Focused(*focused)),
        PlatformEvent::PointerMove { position, .. } => Some(CoreEvent::CursorMoved {
            position: *position,
        }),
        PlatformEvent::PointerLeave { .. } => Some(CoreEvent::CursorLeft),
        PlatformEvent::PointerDown { button, .. } => Some(CoreEvent::MouseInput {
            state: CoreElementState::Pressed,
            button: bridge_button(*button),
        }),
        PlatformEvent::PointerUp { button, .. } => Some(CoreEvent::MouseInput {
            state: CoreElementState::Released,
            button: bridge_button(*button),
        }),
        PlatformEvent::Scroll { delta, .. } => Some(CoreEvent::MouseWheel {
            delta: match *delta {
                ScrollDelta::Lines { x, y } => CoreWheelDelta::Lines { x, y },
                ScrollDelta::Pixels { x, y } => CoreWheelDelta::Pixels { x, y },
                _ => CoreWheelDelta::Pixels { x: 0.0, y: 0.0 },
            },
        }),
        PlatformEvent::KeyInput { event, .. } => Some(CoreEvent::KeyboardInput {
            key: bridge_key(&event.logical_key),
            state: match event.state {
                ElementState::Pressed => CoreElementState::Pressed,
                ElementState::Released => CoreElementState::Released,
            },
            repeat: event.repeat,
            modifiers: bridge_modifiers(event.modifiers),
        }),
        PlatformEvent::ModifiersChanged { modifiers, .. } => {
            Some(CoreEvent::ModifiersChanged(bridge_modifiers(*modifiers)))
        }
        _ => None,
    }
}

fn bridge_button(button: PointerButton) -> CorePointerButton {
    match button {
        PointerButton::Left => CorePointerButton::Left,
        PointerButton::Right => CorePointerButton::Right,
        PointerButton::Middle => CorePointerButton::Middle,
        PointerButton::Back => CorePointerButton::Back,
        PointerButton::Forward => CorePointerButton::Forward,
        PointerButton::Other(code) => CorePointerButton::Other(code),
        _ => CorePointerButton::Other(0),
    }
}

fn bridge_modifiers(modifiers: Modifiers) -> CoreModifiers {
    CoreModifiers {
        shift: modifiers.shift,
        control: modifiers.control,
        alt: modifiers.alt,
        meta: modifiers.meta,
    }
}

fn bridge_key(key: &LogicalKey) -> CoreKey {
    match key {
        LogicalKey::Character(text) => CoreKey::Character(text.clone()),
        LogicalKey::Named(named) => match named {
            NamedKey::Escape => CoreKey::Named(CoreNamedKey::Escape),
            NamedKey::Enter => CoreKey::Named(CoreNamedKey::Enter),
            NamedKey::Tab => CoreKey::Named(CoreNamedKey::Tab),
            NamedKey::Backspace => CoreKey::Named(CoreNamedKey::Backspace),
            NamedKey::Delete => CoreKey::Named(CoreNamedKey::Delete),
            NamedKey::Space => CoreKey::Named(CoreNamedKey::Space),
            NamedKey::ArrowLeft => CoreKey::Named(CoreNamedKey::ArrowLeft),
            NamedKey::ArrowRight => CoreKey::Named(CoreNamedKey::ArrowRight),
            NamedKey::ArrowUp => CoreKey::Named(CoreNamedKey::ArrowUp),
            NamedKey::ArrowDown => CoreKey::Named(CoreNamedKey::ArrowDown),
            NamedKey::Home => CoreKey::Named(CoreNamedKey::Home),
            NamedKey::End => CoreKey::Named(CoreNamedKey::End),
            NamedKey::PageUp => CoreKey::Named(CoreNamedKey::PageUp),
            NamedKey::PageDown => CoreKey::Named(CoreNamedKey::PageDown),
            NamedKey::Shift => CoreKey::Named(CoreNamedKey::Shift),
            NamedKey::Control => CoreKey::Named(CoreNamedKey::Control),
            NamedKey::Alt => CoreKey::Named(CoreNamedKey::Alt),
            NamedKey::Meta => CoreKey::Named(CoreNamedKey::Meta),
            _ => CoreKey::Unidentified,
        },
        _ => CoreKey::Unidentified,
    }
}
