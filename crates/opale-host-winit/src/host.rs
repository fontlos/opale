//! `winit::application::ApplicationHandler` host state, window lifecycle, and command execution.

use std::collections::HashMap;
use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use opale_platform::command::TimerId;
use opale_platform::window::PhysicalSize;
use opale_platform::{
    HostCommand, NativeWindow, PlatformEvent, Viewport, WindowDescriptor, WindowId,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::Window;

use crate::event::{WindowInputState, map_theme, map_window_event};
use crate::keymap::map_cursor;
use crate::{HostHandler, INITIAL_WINDOW_ID, UserEvent};

struct WindowEntry {
    window: Arc<Window>,
    input: WindowInputState,
}

#[derive(Default)]
struct TimerQueue {
    timers: HashMap<TimerId, Instant>,
}

impl TimerQueue {
    fn schedule(&mut self, id: TimerId, now: Instant, after: Duration) {
        if let Some(deadline) = now.checked_add(after) {
            self.timers.insert(id, deadline);
        } else {
            // 极端溢出 (例如 Duration::MAX) 视为永不到期, 移除旧定时且不 panic.
            self.timers.remove(&id);
        }
    }

    fn cancel(&mut self, id: TimerId) {
        self.timers.remove(&id);
    }

    fn due_candidates(&self, now: Instant) -> Vec<TimerId> {
        let mut due: Vec<(Instant, TimerId)> = self
            .timers
            .iter()
            .filter_map(|(&id, &deadline)| (deadline <= now).then_some((deadline, id)))
            .collect();
        // 按 (到期时间, TimerId) 确定性排序, 避免 HashMap 随机遍历顺序.
        due.sort_unstable_by_key(|&(deadline, id)| (deadline, id.get()));
        due.into_iter().map(|(_, id)| id).collect()
    }

    fn take_if_due(&mut self, id: TimerId, now: Instant) -> bool {
        if self
            .timers
            .get(&id)
            .is_some_and(|&deadline| deadline <= now)
        {
            self.timers.remove(&id);
            true
        } else {
            false
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.timers.values().copied().min()
    }
}

pub(crate) struct WinitHost<H> {
    initial_window: WindowDescriptor,
    handler: H,
    windows: HashMap<WindowId, WindowEntry>,
    winit_to_opale: HashMap<winit::window::WindowId, WindowId>,
    timers: TimerQueue,
    commands: Vec<HostCommand>,
    exiting: bool,
    error: Option<Box<dyn Error>>,
}

impl<H: HostHandler> WinitHost<H> {
    pub(crate) fn new(initial_window: WindowDescriptor, handler: H) -> Self {
        Self {
            initial_window,
            handler,
            windows: HashMap::new(),
            winit_to_opale: HashMap::new(),
            timers: TimerQueue::default(),
            commands: Vec::new(),
            exiting: false,
            error: None,
        }
    }

    pub(crate) fn take_error(&mut self) -> Option<Box<dyn Error>> {
        self.error.take()
    }

    fn should_stop(&self) -> bool {
        self.exiting || self.error.is_some()
    }

    fn destroy_all_windows(&mut self) {
        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        for id in ids {
            self.handler.on_window_surface_destroyed(id);
        }
        self.windows.clear();
        self.winit_to_opale.clear();
    }

    fn request_exit(&mut self, event_loop: &ActiveEventLoop) {
        if !self.exiting {
            self.exiting = true;
            self.destroy_all_windows();
            event_loop.exit();
        }
    }

    fn open_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        descriptor: &WindowDescriptor,
    ) -> Result<(), Box<dyn Error>> {
        if self.windows.contains_key(&id) {
            return Ok(());
        }

        let size = descriptor.size();
        let mut attributes = Window::default_attributes()
            .with_title(descriptor.title())
            .with_inner_size(LogicalSize::new(size.width.max(1.0), size.height.max(1.0)))
            .with_resizable(descriptor.resizable())
            .with_decorations(descriptor.decorations())
            .with_transparent(descriptor.transparent())
            .with_visible(descriptor.visible());

        if let Some(min) = descriptor.min_size() {
            attributes = attributes
                .with_min_inner_size(LogicalSize::new(min.width.max(1.0), min.height.max(1.0)));
        }
        if let Some(max) = descriptor.max_size() {
            attributes = attributes
                .with_max_inner_size(LogicalSize::new(max.width.max(1.0), max.height.max(1.0)));
        }

        let window = Arc::new(event_loop.create_window(attributes)?);
        let physical = window.inner_size();
        let viewport = Viewport::new(
            PhysicalSize::new(physical.width, physical.height),
            window.scale_factor(),
        );
        let native: Arc<dyn NativeWindow> = window.clone();

        self.handler
            .on_window_surface_created(id, native, viewport)?;

        let initial_theme = window.theme().map(map_theme);
        let winit_id = window.id();

        self.winit_to_opale.insert(winit_id, id);
        self.windows.insert(
            id,
            WindowEntry {
                window,
                input: WindowInputState::new(viewport),
            },
        );

        self.dispatch_event(
            event_loop,
            PlatformEvent::WindowCreated {
                window: id,
                viewport,
            },
        );
        if !self.should_stop()
            && let Some(theme) = initial_theme
        {
            self.dispatch_event(event_loop, PlatformEvent::ThemeChanged(theme));
        }

        Ok(())
    }

    fn close_window(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        if let Some(entry) = self.windows.remove(&id) {
            self.winit_to_opale.remove(&entry.window.id());
            // 先通知释放渲染 surface, 再允许 OS 窗口被 drop.
            self.handler.on_window_surface_destroyed(id);
            drop(entry);
            self.dispatch_event(event_loop, PlatformEvent::WindowClosed { window: id });
        }
    }

    fn dispatch_event(&mut self, event_loop: &ActiveEventLoop, event: PlatformEvent) {
        if self.should_stop() {
            return;
        }
        self.commands.clear();
        if let Err(error) = self.handler.on_event(event, &mut self.commands) {
            self.fail(event_loop, error);
            return;
        }
        self.execute_commands(event_loop);
    }

    fn execute_commands(&mut self, event_loop: &ActiveEventLoop) {
        // 取出本批命令并在结束时回收容量, 避免命令执行期间重入引发借用冲突与反复堆分配.
        let mut commands = std::mem::take(&mut self.commands);
        for command in commands.drain(..) {
            if self.should_stop() {
                break;
            }
            match command {
                HostCommand::RequestRedraw(id) => {
                    if let Some(entry) = self.windows.get(&id) {
                        entry.window.request_redraw();
                    }
                }
                HostCommand::SetCursor { window, cursor } => {
                    if let Some(entry) = self.windows.get(&window) {
                        entry.window.set_cursor(map_cursor(cursor));
                    }
                }
                HostCommand::SetTitle { window, title } => {
                    if let Some(entry) = self.windows.get(&window) {
                        entry.window.set_title(&title);
                    }
                }
                HostCommand::SetImeAllowed { window, allowed } => {
                    if let Some(entry) = self.windows.get(&window) {
                        entry.window.set_ime_allowed(allowed);
                    }
                }
                HostCommand::SetImeArea { window, area } => {
                    if let Some(entry) = self.windows.get(&window) {
                        entry.window.set_ime_cursor_area(
                            LogicalPosition::new(area.x0, area.y0),
                            LogicalSize::new(area.width().max(1.0), area.height().max(1.0)),
                        );
                    }
                }
                HostCommand::OpenWindow { window, descriptor } => {
                    if let Err(error) = self.open_window(event_loop, window, &descriptor) {
                        self.fail(event_loop, error);
                        break;
                    }
                }
                HostCommand::CloseWindow(id) => {
                    self.close_window(event_loop, id);
                }
                HostCommand::ScheduleTimer { id, after } => {
                    self.timers.schedule(id, Instant::now(), after);
                }
                HostCommand::CancelTimer(id) => {
                    self.timers.cancel(id);
                }
                HostCommand::ExitApp => {
                    self.request_exit(event_loop);
                    break;
                }
                _ => {}
            }
        }
        if commands.capacity() > self.commands.capacity() {
            self.commands = commands;
        }
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Box<dyn Error>) {
        if self.error.is_none() {
            self.error = Some(error);
        }
        self.request_exit(event_loop);
    }
}

impl<H: HostHandler> ApplicationHandler<UserEvent> for WinitHost<H> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.dispatch_event(event_loop, PlatformEvent::Resumed);
        if self.should_stop() {
            return;
        }

        if self.windows.is_empty() {
            let descriptor = self.initial_window.clone();
            if let Err(error) = self.open_window(event_loop, INITIAL_WINDOW_ID, &descriptor) {
                self.fail(event_loop, error);
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        winit_window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        if self.should_stop() {
            return;
        }
        let Some(&window_id) = self.winit_to_opale.get(&winit_window_id) else {
            return;
        };

        if matches!(event, WindowEvent::RedrawRequested) {
            if let Some(entry) = self.windows.get(&window_id) {
                let viewport = entry.input.viewport;
                if let Err(error) = self.handler.on_redraw(window_id, viewport) {
                    self.fail(event_loop, error);
                }
            }
            return;
        }

        let mapped = {
            let Some(entry) = self.windows.get_mut(&window_id) else {
                return;
            };
            map_window_event(window_id, &event, &mut entry.input)
        };

        if let Some(platform_event) = mapped {
            self.dispatch_event(event_loop, platform_event);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        if self.should_stop() {
            return;
        }
        match event {
            UserEvent::Wake => self.dispatch_event(event_loop, PlatformEvent::Wake),
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.should_stop() {
            return;
        }
        let now = Instant::now();
        let expired = self.timers.due_candidates(now);

        for id in expired {
            // 触发前再次确认定时器仍在队列且已到期, 防止同 tick 内前序回调已取消或延后该定时器.
            if !self.timers.take_if_due(id, now) {
                continue;
            }
            self.dispatch_event(event_loop, PlatformEvent::TimerFired(id));
            if self.should_stop() {
                return;
            }
        }

        if let Some(next_deadline) = self.timers.next_deadline() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(next_deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        // 挂起时先销毁全部渲染 surface 再释放窗口句柄, 兼容 Android/iOS 生命周期.
        self.destroy_all_windows();
        self.dispatch_event(event_loop, PlatformEvent::Suspended);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_queue_orders_deterministically_and_skips_same_tick_cancelled_or_rescheduled() {
        let base = Instant::now();
        let mut queue = TimerQueue::default();

        let t1 = TimerId::new(1);
        let t2 = TimerId::new(2);
        let t3 = TimerId::new(3);
        let t4 = TimerId::new(4);

        queue.schedule(t3, base, Duration::from_millis(20));
        queue.schedule(t2, base, Duration::from_millis(10));
        queue.schedule(t1, base, Duration::from_millis(10));
        queue.schedule(t4, base, Duration::from_millis(200));

        let tick = base + Duration::from_millis(50);
        let due = queue.due_candidates(tick);
        assert_eq!(due, vec![t1, t2, t3]);

        // 模拟 t1 触发期间取消了 t2 并把 t3 延后到未来.
        assert!(queue.take_if_due(t1, tick));
        queue.cancel(t2);
        queue.schedule(t3, tick, Duration::from_millis(100));

        assert!(!queue.take_if_due(t2, tick));
        assert!(!queue.take_if_due(t3, tick));
        assert_eq!(
            queue.next_deadline(),
            Some(tick + Duration::from_millis(100))
        );
    }

    #[test]
    fn timer_queue_handles_duration_max_without_panicking() {
        let now = Instant::now();
        let mut queue = TimerQueue::default();
        let id = TimerId::new(9);

        queue.schedule(id, now, Duration::from_millis(5));
        assert!(queue.next_deadline().is_some());

        queue.schedule(id, now, Duration::MAX);
        assert_eq!(queue.next_deadline(), None);
    }
}
