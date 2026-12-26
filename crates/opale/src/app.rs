//! The application driver: host, reactive runtime, headless engine, and renderer composition.

use std::cell::RefCell;
#[cfg(feature = "render-vello-cpu")]
use std::collections::HashMap;
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;

use opale_async::AsyncRuntime;
use opale_core::tree::DirtyFlags;
use opale_core::{Engine, PatchQueue, UiTree};
use opale_host_winit::{HostHandler, INITIAL_WINDOW_ID};
use opale_platform::event::Appearance;
use opale_platform::{
    HostCommand, NativeWindow, PlatformEvent, Viewport, WakeHandle, WindowDescriptor, WindowId,
};
use opale_reactive::{ReactiveRuntime, Signal};
use opale_text::TextSystem;

#[cfg(feature = "render-vello-cpu")]
use opale_render::{Frame, RenderError, RenderTarget, Renderer, SurfaceId, SurfaceSize};
#[cfg(feature = "render-vello-cpu")]
use opale_render_vello_cpu::CpuRenderer;

use crate::mount::{
    SharedPatchQueue, SharedTextSystem, View, drain_patches_until_quiescent,
    mount_root_view_with_text,
};
use crate::theme::{Theme, ThemeMode, provide_theme_on_scope};

/// Upload any newly discovered fonts queued by `text` to `renderer`.
#[cfg(feature = "render-vello-cpu")]
pub fn sync_pending_fonts(
    text: &SharedTextSystem,
    renderer: &mut dyn Renderer,
) -> Result<(), RenderError> {
    let pending = text.borrow_mut().drain_pending_fonts();
    for (font_id, font_data) in pending {
        renderer.upload_font(font_id, &font_data)?;
    }
    Ok(())
}

/// The application entry point.
///
/// `App` is the composition root wiring the platform host, [`ReactiveRuntime`],
/// deferred [`PatchQueue`], [`TextSystem`], multi-window headless [`Engine`],
/// and the rendering backend. Call [`App::run`] for declarative reactive UIs or
/// [`App::run_tree`] for a low-level prebuilt [`UiTree`].
pub struct App {
    window: WindowDescriptor,
    runtime: ReactiveRuntime,
    async_rt: AsyncRuntime,
    theme_mode: ThemeMode,
    theme: Signal<Theme>,
    custom_theme: bool,
    patches: SharedPatchQueue,
    text: SharedTextSystem,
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
        let runtime = ReactiveRuntime::new();
        let async_rt = AsyncRuntime::new();
        // 将 AsyncRuntime 与根 Theme 信号挂到根作用域上下文, 供所有视图直接读取.
        let theme = runtime.enter(|| {
            let root = runtime.root_scope();
            root.provide_context(async_rt.clone());
            let theme = root.create_signal(Theme::dark());
            provide_theme_on_scope(root, theme.read_only());
            theme
        });

        Self {
            window: WindowDescriptor::default(),
            runtime,
            async_rt,
            theme_mode: ThemeMode::Dark,
            theme,
            custom_theme: false,
            patches: Rc::new(RefCell::new(PatchQueue::new())),
            text: Rc::new(RefCell::new(TextSystem::default())),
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

    /// Set the application's theme selection mode (`Dark`, `Light`, or `System`).
    ///
    /// When set to [`ThemeMode::System`], OS appearance changes (`PlatformEvent::ThemeChanged`)
    /// automatically hot-swap the root [`Theme`] signal without rebuilding the view tree.
    pub fn with_theme_mode(mut self, mode: ThemeMode) -> Self {
        self.theme_mode = mode;
        self.custom_theme = false;
        let next = match mode {
            ThemeMode::Dark => Theme::dark(),
            ThemeMode::Light => Theme::light(),
            ThemeMode::System => Theme::dark(),
        };
        self.runtime.batch(|| {
            let mut sig = self.theme;
            sig.set_if_changed(next);
        });
        self
    }

    /// Set an explicit custom root [`Theme`] (disabling automatic OS dark/light overrides).
    pub fn with_theme(mut self, theme: Theme) -> Self {
        self.theme_mode = if theme.is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        self.custom_theme = true;
        self.runtime.batch(|| {
            let mut sig = self.theme;
            sig.set_if_changed(theme);
        });
        self
    }

    /// Register custom in-memory OpenType/TrueType font bytes (`ttf`, `otf`, `ttc`, `otc`).
    pub fn with_font_bytes(self, bytes: impl Into<Arc<[u8]>>) -> Self {
        self.text.borrow_mut().register_font_bytes(bytes);
        self
    }

    /// Mount a declarative reactive [`View`] and run the platform event loop.
    ///
    /// `builder` runs inside the runtime's root scope so implicit reactive
    /// constructors (`create_signal`, `create_memo`, `create_effect`) bind automatically.
    pub fn run<V: View>(mut self, builder: impl FnOnce() -> V) -> Result<(), Box<dyn Error>> {
        let tree = mount_root_view_with_text(&self.runtime, &self.patches, &self.text, builder);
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

    fn pump_async_and_patches(&mut self, window_id: WindowId, commands: &mut Vec<HostCommand>) {
        // 交替驱动异步任务与结构补丁直到静止: 保证 Show/ForEach 新挂载的 spawn_local/sleep 当帧生效.
        for _ in 0..8 {
            let did_async = self.runtime.batch(|| self.async_rt.pump(commands));
            let touched = self.flush_reactive_patches(window_id, commands);
            if !did_async && touched.is_empty() {
                break;
            }
        }
    }

    fn flush_reactive_patches(
        &mut self,
        window_id: WindowId,
        commands: &mut Vec<HostCommand>,
    ) -> DirtyFlags {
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
            touched
        } else {
            DirtyFlags::NONE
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
        self.async_rt.attach_wake(wake.clone());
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

        if let PlatformEvent::TimerFired(timer_id) = &event {
            self.async_rt.fire_timer(*timer_id);
        }

        // 将单次输入事件的全部信号写入自动合并在一次 batch flush 内.
        self.runtime.batch(|| {
            if let PlatformEvent::ThemeChanged(sys_theme) = &event
                && self.theme_mode == ThemeMode::System
                && !self.custom_theme
            {
                let dark = !matches!(sys_theme.appearance, Appearance::Light);
                let mut sig = self.theme;
                sig.set_if_changed(Theme::for_dark(dark));
            }
            self.engine.handle_event(&event, commands);
        });

        let target_window = event.window_id().unwrap_or(INITIAL_WINDOW_ID);
        self.pump_async_and_patches(target_window, commands);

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
            // 按需将本帧排版首次命中的字体上传到渲染器, 再提交渲染.
            sync_pending_fonts(&self.text, &mut self.renderer)?;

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

    use opale_platform::Point;
    use opale_platform::event::{
        ElementState, KeyEvent, LogicalKey, Modifiers, PhysicalKey, PointerButton, PointerId,
        PointerType,
    };
    use opale_platform::window::PhysicalSize;
    use opale_scene::Color;
    use opale_text::FontFamily;

    use super::*;
    use crate::layout::Alignment;
    use crate::mount::mount_root_view;
    use crate::view::{ViewExt, button, column, container, label, rect, text_input};
    use crate::views::tests::build_deterministic_text_system;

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

    #[test]
    fn headless_click_updates_label_text_syncs_fonts_and_changes_offscreen_pixels() {
        let rt = ReactiveRuntime::new();
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let text = build_deterministic_text_system();
        let mut expanded = rt.enter(|| rt.root_scope().create_signal(false));

        let fg = Color::from_rgb8(240, 240, 255);
        let bg = Color::from_rgb8(16, 16, 24);

        // 顶部左对齐响应文本 ("A" -> "AAAA", 每字 12px 宽) + 下方 100x40 文本按钮.
        let tree = mount_root_view_with_text(&rt, &patches, &text, || {
            container().background(bg).padding(10.0).child(
                column()
                    .gap(16.0)
                    .child(
                        label(move || {
                            if expanded.get() {
                                "AAAA".to_owned()
                            } else {
                                "A".to_owned()
                            }
                        })
                        .family(FontFamily::named("OpaleTest"))
                        .font_size(20.0)
                        .color(fg),
                    )
                    .child(
                        button(
                            label("GO")
                                .family(FontFamily::named("OpaleTest"))
                                .font_size(16.0)
                                .color(fg),
                        )
                        .size(100.0, 40.0)
                        .on_click(move || expanded.set(true)),
                    ),
            )
        });

        let win = WindowId::new(1);
        let vp = Viewport::new(PhysicalSize::new(140, 120), 1.0);
        let mut engine = Engine::new();
        engine.add_window(win, tree, vp);

        let mut renderer = CpuRenderer::new();
        let target = renderer
            .create_offscreen(SurfaceSize::new(140, 120))
            .unwrap();

        // 第一帧: 同步字体并离屏渲染 "A".
        // padding=(10,10), 第 1 个字位于 x in [11..21], 第 4 个字位于 x in [47..57].
        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            sync_pending_fonts(&text, &mut renderer).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(bg));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        let before = renderer.readback_rgba(target).unwrap();
        let first_glyph_lit =
            (10..24).any(|x| (12..32).any(|y| before.pixel(x, y) == Some([240, 240, 255, 255])));
        let fourth_glyph_before =
            (46..60).any(|x| (12..32).any(|y| before.pixel(x, y) == Some([240, 240, 255, 255])));
        assert!(first_glyph_lit, "expected first glyph pixels for 'A'");
        assert!(
            !fourth_glyph_before,
            "fourth glyph slot should be empty before click"
        );

        // 点击按钮中心 (恰好覆盖按钮内的 label("GO"), 顺带验证 Label 透传点击至 Button).
        let click_pos = Point::new(60.0, 70.0);
        let mut commands = Vec::new();
        for event in [
            PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: click_pos,
                modifiers: Modifiers::default(),
            },
            PlatformEvent::PointerUp {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: click_pos,
                modifiers: Modifiers::default(),
            },
        ] {
            rt.batch(|| {
                engine.handle_event(&event, &mut commands);
            });
        }
        let touched = drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
        assert!(touched.contains(DirtyFlags::LAYOUT | DirtyFlags::PAINT));

        // 第二帧: 文本变为 "AAAA", 第 4 个字位置应点亮为前景色像素!
        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            sync_pending_fonts(&text, &mut renderer).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(bg));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        let after = renderer.readback_rgba(target).unwrap();
        let fourth_glyph_after =
            (46..60).any(|x| (12..32).any(|y| after.pixel(x, y) == Some([240, 240, 255, 255])));
        assert!(
            fourth_glyph_after,
            "expected fourth glyph pixels after clicking button to render 'AAAA'"
        );
    }

    #[test]
    fn headless_text_input_renders_caret_and_typed_glyphs_offscreen() {
        let rt = ReactiveRuntime::new();
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let text = build_deterministic_text_system();
        let value = rt.enter(|| rt.root_scope().create_signal(String::new()));

        let bg = Color::from_rgb8(20, 20, 30);
        let fg = Color::from_rgb8(245, 245, 250);
        let caret_color = Color::from_rgb8(80, 220, 120);

        let tree = mount_root_view_with_text(&rt, &patches, &text, move || {
            container().background(bg).padding(10.0).child(
                text_input(value)
                    .family(FontFamily::named("OpaleTest"))
                    .font_size(20.0)
                    .size(120.0, 40.0)
                    .background(bg)
                    .color(fg)
                    .caret_color(caret_color),
            )
        });

        let win = WindowId::new(1);
        let vp = Viewport::new(PhysicalSize::new(140, 60), 1.0);
        let mut engine = Engine::new();
        engine.add_window(win, tree, vp);

        let mut renderer = CpuRenderer::new();
        let target = renderer
            .create_offscreen(SurfaceSize::new(140, 60))
            .unwrap();

        // 先执行首帧布局, 确保控件拥有有效命中区域后再模拟点击.
        engine.prepare_frame(win).unwrap();

        // 1. 点击输入框获取焦点并渲染 -> 应可见绿色光标像素.
        let mut commands = Vec::new();
        let click = PlatformEvent::PointerDown {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(30.0, 30.0),
            modifiers: Modifiers::default(),
        };
        rt.batch(|| {
            engine.handle_event(&click, &mut commands);
        });
        drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);

        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            sync_pending_fonts(&text, &mut renderer).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(bg));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        let img_caret = renderer.readback_rgba(target).unwrap();
        let caret_visible = (16..34).any(|x| {
            (14..46).any(|y| {
                img_caret
                    .pixel(x, y)
                    .is_some_and(|px| px[1] > 180 && px[0] < 120)
            })
        });
        assert!(
            caret_visible,
            "expected green caret pixels inside focused TextInput"
        );

        // 2. 键入 "AA" 后离屏渲染 -> 输入框内应出现白色字形像素.
        for ch in ["A", "A"] {
            let ev = PlatformEvent::KeyInput {
                window: win,
                event: KeyEvent {
                    logical_key: LogicalKey::Character(ch.to_owned()),
                    physical_key: PhysicalKey::KeyA,
                    state: ElementState::Pressed,
                    repeat: false,
                    modifiers: Modifiers::default(),
                    text: Some(ch.to_owned()),
                },
            };
            rt.batch(|| {
                engine.handle_event(&ev, &mut commands);
            });
            drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
        }
        assert_eq!(rt.enter(|| value.get()), "AA");

        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            sync_pending_fonts(&text, &mut renderer).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(bg));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        let img_text = renderer.readback_rgba(target).unwrap();
        let glyph_visible =
            (20..50).any(|x| (14..46).any(|y| img_text.pixel(x, y) == Some([245, 245, 250, 255])));
        assert!(
            glyph_visible,
            "expected rendered foreground glyph pixels after typing into TextInput"
        );
    }

    #[test]
    fn headless_opacity_and_visible_modifiers_change_offscreen_pixels() {
        let rt = ReactiveRuntime::new();
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let mut alpha = rt.enter(|| rt.root_scope().create_signal(0.5_f32));
        let mut shown = rt.enter(|| rt.root_scope().create_signal(true));

        let tree = mount_root_view(&rt, &patches, move || {
            container().background(Color::BLACK).child(
                rect()
                    .size(40.0, 40.0)
                    .background(Color::from_rgb8(255, 0, 0))
                    .opacity(alpha)
                    .visible(shown),
            )
        });

        let win = WindowId::new(1);
        let vp = Viewport::new(PhysicalSize::new(40, 40), 1.0);
        let mut engine = Engine::new();
        engine.add_window(win, tree, vp);

        let mut renderer = CpuRenderer::new();
        let target = renderer.create_offscreen(SurfaceSize::new(40, 40)).unwrap();

        // 1. opacity = 0.5 叠在纯黑背景上 -> R 通道接近 128.
        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(Color::BLACK));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        let half = renderer
            .readback_rgba(target)
            .unwrap()
            .pixel(20, 20)
            .unwrap();
        assert!(
            (120..=136).contains(&half[0]),
            "expected half-alpha red pixel, got {half:?}"
        );

        // 2. visible = false -> 跳过绘制, 像素恢复纯黑; 随后恢复 opacity = 1.0 & visible = true -> 纯红.
        rt.batch(|| shown.set(false));
        drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(Color::BLACK));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        assert_eq!(
            renderer.readback_rgba(target).unwrap().pixel(20, 20),
            Some([0, 0, 0, 255])
        );

        rt.batch(|| {
            alpha.set(1.0);
            shown.set(true);
        });
        drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(Color::BLACK));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        assert_eq!(
            renderer.readback_rgba(target).unwrap().pixel(20, 20),
            Some([255, 0, 0, 255])
        );
    }

    #[test]
    fn headless_theme_hot_swap_and_clip_rounded_change_offscreen_pixels() {
        use crate::style::{Theme, theme_provider, use_theme};

        let rt = ReactiveRuntime::new();
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let mut is_dark = rt.enter(|| rt.root_scope().create_signal(true));

        let tree = mount_root_view(&rt, &patches, move || {
            theme_provider(
                move || Theme::for_dark(is_dark.get()),
                move || {
                    let theme = use_theme();
                    container()
                        .background(move || theme.with(|t| t.colors.backdrop))
                        .child(
                            rect()
                                .size(60.0, 60.0)
                                .background(Color::from_rgb8(255, 0, 0))
                                .clip_rounded(20.0),
                        )
                },
            )
        });

        let win = WindowId::new(1);
        let vp = Viewport::new(PhysicalSize::new(60, 60), 1.0);
        let mut engine = Engine::new();
        engine.add_window(win, tree, vp);

        let mut renderer = CpuRenderer::new();
        let target = renderer.create_offscreen(SurfaceSize::new(60, 60)).unwrap();

        // 1. 深色主题: 圆角外像素 (1, 1) 被 clip_rounded(20) 裁切而露出深色背景, 中心 (30, 30) 为纯红.
        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(Color::BLACK));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        let img_dark = renderer.readback_rgba(target).unwrap();
        let dark_corner = img_dark.pixel(1, 1).unwrap();
        let dark_center = img_dark.pixel(30, 30).unwrap();
        assert_eq!(dark_center, [255, 0, 0, 255]);
        assert!(
            dark_corner[0] < 60 && dark_corner[1] < 60 && dark_corner[2] < 60,
            "expected clipped corner to show dark backdrop, got {dark_corner:?}"
        );

        // 2. 热切换至浅色主题: 仅标 PAINT, 圆角外像素切换为明亮浅色背景.
        rt.batch(|| is_dark.set(false));
        let touched = drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
        assert!(touched.contains(DirtyFlags::PAINT));
        assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

        {
            let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
            let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(Color::BLACK));
            renderer
                .render(RenderTarget::Offscreen(target), &frame)
                .unwrap();
        }
        let img_light = renderer.readback_rgba(target).unwrap();
        let light_corner = img_light.pixel(1, 1).unwrap();
        assert!(
            light_corner[0] > 200 && light_corner[1] > 200 && light_corner[2] > 200,
            "expected clipped corner to show light backdrop, got {light_corner:?}"
        );
    }
}
