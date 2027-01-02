//! Pure multi-window headless engine coordinating windows, events, patches, and frames.

use std::collections::HashMap;

use kurbo::{Point, Rect};
use opale_platform::{HostCommand, PlatformEvent, Viewport, WindowId};
use opale_scene::Scene;

use crate::PatchQueue;
use crate::tree::{DirtyFlags, UiTree};

/// Prepared frame data returned by [`Engine::prepare_frame_with_damage`].
#[derive(Clone, Copy, Debug)]
pub struct PreparedFrame<'a> {
    /// Recorded display list for the window.
    pub scene: &'a Scene,
    /// Active window viewport.
    pub viewport: Viewport,
    /// Coalesced logical damage rectangles since the previous prepared frame:
    /// - `None`: the entire viewport must be rendered (initial frame, resize, scale change, or damage overflow).
    /// - `Some(&[])`: nothing visually changed since the previous prepared frame.
    /// - `Some(rects)`: merged logical dirty rectangles covering every visual change.
    pub damage: Option<&'a [Rect]>,
}

struct WindowState {
    tree: UiTree,
    viewport: Viewport,
    scene: Scene,
    last_damage: Option<Vec<Rect>>,
    force_full_damage: bool,
}

/// Pure headless multi-window UI engine.
///
/// `Engine` owns one [`UiTree`] and [`Scene`] per live [`WindowId`]. Platform
/// hosts (or headless tests) feed [`PlatformEvent`] values and [`PatchQueue`]
/// batches into `Engine`, execute emitted [`HostCommand`]s, and pass the
/// prepared [`Scene`] to any renderer backend.
#[derive(Default)]
pub struct Engine {
    windows: HashMap<WindowId, WindowState>,
}

impl Engine {
    /// Create an empty headless engine with no windows registered.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a window with its root [`UiTree`] and initial [`Viewport`].
    pub fn add_window(&mut self, id: WindowId, tree: UiTree, viewport: Viewport) {
        self.windows.insert(
            id,
            WindowState {
                tree,
                viewport,
                scene: Scene::new(),
                last_damage: None,
                force_full_damage: true,
            },
        );
    }

    /// Remove a window and its retained tree. Returns `true` if the window existed.
    pub fn remove_window(&mut self, id: WindowId) -> bool {
        self.windows.remove(&id).is_some()
    }

    /// Number of currently registered windows.
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// Snapshot of all currently registered window identifiers in deterministic order.
    pub fn window_ids(&self) -> Vec<WindowId> {
        let mut ids: Vec<WindowId> = self.windows.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Borrow a window's retained [`UiTree`].
    pub fn tree(&self, id: WindowId) -> Option<&UiTree> {
        self.windows.get(&id).map(|state| &state.tree)
    }

    /// Mutably borrow a window's retained [`UiTree`].
    pub fn tree_mut(&mut self, id: WindowId) -> Option<&mut UiTree> {
        self.windows.get_mut(&id).map(|state| &mut state.tree)
    }

    /// Read the cached [`Viewport`] of a window.
    pub fn viewport(&self, id: WindowId) -> Option<Viewport> {
        self.windows.get(&id).map(|state| state.viewport)
    }

    /// Apply a batch of deferred [`PatchQueue`] mutations to `window_id`.
    ///
    /// Automatically reconciles interaction state and appends [`HostCommand::RequestRedraw`]
    /// if any visual, layout, or transform facet was invalidated.
    pub fn apply_patches(
        &mut self,
        window_id: WindowId,
        queue: &mut PatchQueue,
        commands: &mut Vec<HostCommand>,
    ) -> DirtyFlags {
        if !self.windows.contains_key(&window_id) {
            let _ = queue.take_all();
            return DirtyFlags::NONE;
        }
        self.flush_window_with(window_id, commands, |tree, viewport, cmds| {
            let touched = tree.apply_patches(queue);
            if !touched.is_empty() {
                tree.reconcile_interaction(window_id, viewport, cmds);
            }
            touched
        })
    }

    /// Execute a custom patch/reconcile pass against `window_id` and automatically emit
    /// [`HostCommand::RequestRedraw`] when the returned [`DirtyFlags`] require a redraw.
    pub fn flush_window_with(
        &mut self,
        window_id: WindowId,
        commands: &mut Vec<HostCommand>,
        f: impl FnOnce(&mut UiTree, &Viewport, &mut Vec<HostCommand>) -> DirtyFlags,
    ) -> DirtyFlags {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return DirtyFlags::NONE;
        };
        let touched = f(&mut state.tree, &state.viewport, commands);
        if touched.needs_redraw() {
            commands.push(HostCommand::RequestRedraw(window_id));
        }
        touched
    }

    /// Process a normalized [`PlatformEvent`] and emit resulting [`HostCommand`]s.
    ///
    /// Returns `true` if a widget handled the event.
    pub fn handle_event(&mut self, event: &PlatformEvent, commands: &mut Vec<HostCommand>) -> bool {
        match event {
            PlatformEvent::WindowCreated { window, viewport }
            | PlatformEvent::WindowResized { window, viewport }
            | PlatformEvent::WindowScaleChanged { window, viewport } => {
                if let Some(state) = self.windows.get_mut(window) {
                    if state.viewport != *viewport {
                        state.force_full_damage = true;
                    }
                    state.viewport = *viewport;
                    commands.push(HostCommand::RequestRedraw(*window));
                }
                false
            }
            PlatformEvent::WindowCloseRequested { window } => {
                if self.windows.len() <= 1 {
                    commands.push(HostCommand::ExitApp);
                } else {
                    commands.push(HostCommand::CloseWindow(*window));
                }
                true
            }
            PlatformEvent::WindowClosed { window } => {
                self.windows.remove(window);
                if self.windows.is_empty() {
                    commands.push(HostCommand::ExitApp);
                }
                false
            }
            _ => {
                let Some(window_id) = event.window_id() else {
                    return false;
                };
                let Some(state) = self.windows.get_mut(&window_id) else {
                    return false;
                };
                state
                    .tree
                    .dispatch_event(window_id, state.viewport, event, commands)
            }
        }
    }

    /// Run incremental layout and cached scene recording for `window_id`,
    /// returning the prepared [`Scene`] and [`Viewport`].
    ///
    /// Clean frames skip re-recording so [`Scene::revision`](opale_scene::Scene::revision)
    /// stays stable until visual state actually changes.
    pub fn prepare_frame(&mut self, window_id: WindowId) -> Option<(&Scene, Viewport)> {
        self.prepare_frame_with_damage(window_id)
            .map(|prepared| (prepared.scene, prepared.viewport))
    }

    /// Run incremental layout and cached scene recording for `window_id`, returning
    /// the prepared [`Scene`], [`Viewport`], and coalesced logical damage rectangles.
    pub fn prepare_frame_with_damage(&mut self, window_id: WindowId) -> Option<PreparedFrame<'_>> {
        let state = self.windows.get_mut(&window_id)?;
        state.tree.layout(state.viewport);
        if state.tree.needs_paint() || state.scene.is_empty() {
            state.scene.clear();
            let viewport_rect = Rect::from_origin_size(Point::ZERO, state.viewport.logical_size());
            let damage = state
                .tree
                .paint_with_damage(&mut state.scene, viewport_rect);
            state.last_damage = if state.force_full_damage {
                None
            } else {
                damage
            };
            state.force_full_damage = false;
        } else if state.force_full_damage {
            state.last_damage = None;
            state.force_full_damage = false;
        } else {
            // 树与场景均无变化, 返回空脏区切片供上层短路重光栅化.
            state.last_damage = Some(Vec::new());
        }
        Some(PreparedFrame {
            scene: &state.scene,
            viewport: state.viewport,
            damage: state.last_damage.as_deref(),
        })
    }

    /// Release excess scratch buffers, trailing arena capacity, and oversized scene
    /// pools across all windows during idle or suspended periods.
    pub fn trim_idle(&mut self) {
        for state in self.windows.values_mut() {
            state.tree.trim_idle();
            state.scene.trim_excess();
            if let Some(damage) = state.last_damage.as_mut()
                && damage.capacity() > damage.len().saturating_mul(2).max(16)
            {
                damage.shrink_to_fit();
            }
        }
        if self.windows.capacity() > self.windows.len().saturating_mul(2).max(8) {
            self.windows.shrink_to_fit();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use opale_platform::window::PhysicalSize;
    use opale_scene::Color;

    use super::*;
    use crate::layout::BoxConstraints;
    use crate::widget::{Flex, LayoutCx, PaintCx, Widget};

    fn vp(w: u32, h: u32) -> Viewport {
        Viewport::new(PhysicalSize::new(w, h), 1.0)
    }

    #[test]
    fn engine_handles_patches_incremental_paint_cache_and_multi_window_close() {
        struct CountingBox {
            color: Color,
            paints: Rc<Cell<usize>>,
            layouts: Rc<Cell<usize>>,
        }

        impl Widget for CountingBox {
            fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> kurbo::Size {
                self.layouts.set(self.layouts.get() + 1);
                bc.constrain(kurbo::Size::new(50.0, 50.0))
            }

            fn paint(&mut self, cx: &mut PaintCx<'_>) {
                self.paints.set(self.paints.get() + 1);
                let bounds = cx.bounds();
                cx.scene().fill_rect(bounds, self.color);
            }

            fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
                Some(self)
            }
        }

        let left_paints = Rc::new(Cell::new(0));
        let left_layouts = Rc::new(Cell::new(0));
        let right_paints = Rc::new(Cell::new(0));
        let right_layouts = Rc::new(Cell::new(0));

        let mut tree = UiTree::new(Flex::row());
        let left = tree
            .add_child(
                tree.root_id(),
                CountingBox {
                    color: Color::BLACK,
                    paints: Rc::clone(&left_paints),
                    layouts: Rc::clone(&left_layouts),
                },
            )
            .expect("root exists");
        let _right = tree
            .add_child(
                tree.root_id(),
                CountingBox {
                    color: Color::WHITE,
                    paints: Rc::clone(&right_paints),
                    layouts: Rc::clone(&right_layouts),
                },
            )
            .expect("root exists");

        let win1 = WindowId::new(1);
        let win2 = WindowId::new(2);

        let mut engine = Engine::new();
        engine.add_window(win1, tree, vp(200, 100));
        engine.add_window(win2, UiTree::new(Flex::row()), vp(100, 100));

        // 首次帧绘制: 左右节点各 layout 1 次, paint 1 次.
        assert!(engine.prepare_frame(win1).is_some());
        assert_eq!((left_layouts.get(), left_paints.get()), (1, 1));
        assert_eq!((right_layouts.get(), right_paints.get()), (1, 1));

        // 第二帧无脏位: 两侧均完全命中布局与 SceneFragment 缓存 (0 次重算与重绘).
        assert!(engine.prepare_frame(win1).is_some());
        assert_eq!((left_layouts.get(), left_paints.get()), (1, 1));
        assert_eq!((right_layouts.get(), right_paints.get()), (1, 1));

        // 仅通过 PatchQueue 更新左侧纯视觉颜色 (DirtyFlags::PAINT):
        // 跳过全部布局, 仅左侧重绘, 右侧继续命中 SceneFragment 缓存!
        let mut patches = PatchQueue::new();
        patches.update_widget(left, DirtyFlags::PAINT, |w| {
            if let Some(boxed) = w.as_any_mut().and_then(|a| a.downcast_mut::<CountingBox>()) {
                boxed.color = Color::from_rgb8(255, 0, 0);
            }
        });
        let mut commands = Vec::new();
        engine.apply_patches(win1, &mut patches, &mut commands);
        assert_eq!(commands, vec![HostCommand::RequestRedraw(win1)]);

        assert!(engine.prepare_frame(win1).is_some());
        assert_eq!((left_layouts.get(), left_paints.get()), (1, 2));
        assert_eq!((right_layouts.get(), right_paints.get()), (1, 1));

        // 多窗口关闭语义: 关闭次窗口发 CloseWindow, 关闭最后一个窗口发 ExitApp.
        commands.clear();
        engine.handle_event(
            &PlatformEvent::WindowCloseRequested { window: win2 },
            &mut commands,
        );
        assert_eq!(commands, vec![HostCommand::CloseWindow(win2)]);

        commands.clear();
        engine.handle_event(&PlatformEvent::WindowClosed { window: win2 }, &mut commands);
        assert_eq!(engine.window_count(), 1);
        assert!(commands.is_empty());

        engine.handle_event(
            &PlatformEvent::WindowCloseRequested { window: win1 },
            &mut commands,
        );
        assert_eq!(commands, vec![HostCommand::ExitApp]);
    }
}
