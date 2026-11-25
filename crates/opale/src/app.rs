//! The application driver: host, reactive runtime, headless engine, and renderer composition.

use std::cell::RefCell;
#[cfg(feature = "render-vello-cpu")]
use std::collections::HashMap;
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;

use opale_core::{DirtyFlags, Engine, PatchQueue, UiTree};
use opale_host_winit::{HostHandler, INITIAL_WINDOW_ID};
use opale_platform::{
    HostCommand, NativeWindow, PlatformEvent, Viewport, WakeHandle, WindowDescriptor, WindowId,
};
use opale_reactive::ReactiveRuntime;

#[cfg(feature = "render-vello-cpu")]
use opale_render::{Frame, RenderTarget, Renderer, SurfaceId, SurfaceSize};
#[cfg(feature = "render-vello-cpu")]
use opale_render_vello_cpu::CpuRenderer;

use crate::mount::{SharedPatchQueue, View, drain_patches_until_quiescent, mount_root_view};

/// The application entry point.
///
/// `App` is the composition root wiring the platform host, [`ReactiveRuntime`],
/// deferred [`PatchQueue`], multi-window headless [`Engine`], and the rendering
/// backend. Call [`App::run`] for declarative reactive UIs or [`App::run_tree`]
/// for a low-level prebuilt [`UiTree`].
pub struct App {
    window: WindowDescriptor,
    runtime: ReactiveRuntime,
    patches: SharedPatchQueue,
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
            runtime: ReactiveRuntime::new(),
            patches: Rc::new(RefCell::new(PatchQueue::new())),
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

    /// Mount a declarative reactive [`View`] and run the platform event loop.
    ///
    /// `builder` runs inside the runtime's root scope so implicit reactive
    /// constructors (`create_signal`, `create_memo`, `create_effect`) bind automatically.
    pub fn run<V: View>(mut self, builder: impl FnOnce() -> V) -> Result<(), Box<dyn Error>> {
        let tree = mount_root_view(&self.runtime, &self.patches, builder);
        self.initial_tree = Some(tree);
        let descriptor = self.window.clone();
        opale_host_winit::run_with(descriptor, self)
    }

    /// Run the event loop with a low-level prebuilt [`UiTree`] for the initial window.
    pub fn run_tree(mut self, tree: UiTree) -> Result<(), Box<dyn Error>> {
        self.initial_tree = Some(tree);
        let descriptor = self.window.clone();
        opale_host_winit::run_with(descriptor, self)
    }

    fn flush_reactive_patches(&mut self, window_id: WindowId, commands: &mut Vec<HostCommand>) {
        if let Some(tree) = self.engine.tree_mut(window_id) {
            let touched = drain_patches_until_quiescent(&self.runtime, tree, &self.patches);
            if touched.intersects(
                DirtyFlags::LAYOUT
                    | DirtyFlags::SUBTREE_LAYOUT
                    | DirtyFlags::PAINT
                    | DirtyFlags::SUBTREE_PAINT
                    | DirtyFlags::TRANSFORM,
            ) {
                commands.push(HostCommand::RequestRedraw(window_id));
            }
        }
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

        // 将单次输入事件的全部信号写入自动合并在一次 batch flush 内.
        self.runtime.batch(|| {
            self.engine.handle_event(&event, commands);
        });

        let target_window = event.window_id().unwrap_or(INITIAL_WINDOW_ID);
        self.flush_reactive_patches(target_window, commands);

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

#[cfg(all(test, feature = "render-vello-cpu"))]
mod tests {
    #![allow(clippy::unwrap_used)]

    use opale_platform::{Modifiers, PhysicalSize, Point, PointerButton, PointerId, PointerType};
    use opale_scene::Color;

    use super::*;
    use crate::style::Alignment;
    use crate::view::{button, column, container, rect};

    #[test]
    fn headless_click_updates_signal_patches_tree_and_changes_offscreen_pixels() {
        let rt = ReactiveRuntime::new();
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let mut active = rt.enter(|| rt.root_scope().create_signal(false));

        let blue = Color::from_rgb8(40, 120, 240);
        let green = Color::from_rgb8(40, 210, 120);

        // 顶部 80x40 指示块 + 下方 80x40 可点击按钮, 居中于 100x100 画布.
        let tree = mount_root_view(&rt, &patches, || {
            container()
                .background(Color::from_rgb8(20, 20, 30))
                .align(Alignment::CENTER)
                .child(
                    column()
                        .gap(10.0)
                        .child(
                            rect()
                                .size(80.0, 40.0)
                                .background(move || if active.get() { green } else { blue }),
                        )
                        .child(
                            button(rect().size(20.0, 20.0))
                                .size(80.0, 40.0)
                                .on_click(move || active.update(|v| *v = !*v)),
                        ),
                )
        });

        let win = WindowId::new(1);
        let vp = Viewport::new(PhysicalSize::new(100, 100), 1.0);
        let mut engine = Engine::new();
        engine.add_window(win, tree, vp);

        let mut renderer = CpuRenderer::new();
        let target = renderer
            .create_offscreen(SurfaceSize::new(100, 100))
            .unwrap();

        // 第一帧: 指示块中心 (50, 25) 应渲染为蓝色.
        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(Color::BLACK));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        let before = renderer.readback_rgba(target).unwrap();
        let px_before = before.pixel(50, 25).unwrap();
        assert_eq!(px_before, [40, 120, 240, 255]);

        // 模拟点击下方按钮中心 (50, 75).
        let mut commands = Vec::new();
        let down = PlatformEvent::PointerDown {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(50.0, 75.0),
            modifiers: Modifiers::default(),
        };
        let up = PlatformEvent::PointerUp {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(50.0, 75.0),
            modifiers: Modifiers::default(),
        };

        rt.batch(|| {
            engine.handle_event(&down, &mut commands);
            engine.handle_event(&up, &mut commands);
        });
        let touched = drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
        assert!(touched.contains(DirtyFlags::PAINT));
        assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

        // 第二帧: 指示块中心 (50, 25) 应变为绿色!
        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(Color::BLACK));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        let after = renderer.readback_rgba(target).unwrap();
        let px_after = after.pixel(50, 25).unwrap();
        assert_eq!(px_after, [40, 210, 120, 255]);
    }
}
