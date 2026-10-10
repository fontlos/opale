//! The winit runner for Opale.
//!
//! The runner owns the platform event loop, creates the native window and
//! normalizes platform events into [`opale_core::Event`] values. The handler
//! still receives the native window on `resumed`, because the renderer needs a
//! `raw-window-handle` handle to create its surface.

// 负责平台事件循环与窗口创建.
// 事件在这里归一化成 core 的 Event; 窗口句柄只在 resumed 时交给上层.
// handler 和窗口都在 UI 线程, 所以这里不要求 Send.

use std::error::Error;
use std::sync::Arc;

use opale_core::{
    ElementState, Event, EventResponse, Key, Modifiers, NamedKey, Notifier, NotifierBackend,
    PhysicalSize, Point, PointerButton, Viewport, WheelDelta, WindowConfig, WindowContext,
    WindowId,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState as WinitElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey as WinitNamedKey};
pub use winit::window::Window;

/// A handler receiving normalized events and lifecycle callbacks.
///
/// The native window is passed to [`resumed`](RunnerHandler::resumed) so the
/// renderer can create a surface; all input events use core types.
pub trait RunnerHandler {
    /// The window was created or recreated.
    fn resumed(
        &mut self,
        window: &Arc<Window>,
        context: &WindowContext,
    ) -> Result<(), Box<dyn Error>>;

    /// A normalized event arrived.
    fn event(
        &mut self,
        context: &WindowContext,
        event: Event,
    ) -> Result<EventResponse, Box<dyn Error>>;

    /// The window should draw and present a frame.
    fn redraw(&mut self, context: &WindowContext) -> Result<(), Box<dyn Error>>;

    /// The window is going away (for example the app was suspended).
    fn suspended(&mut self) {}
}

/// Run the event loop with the window configuration and no renderer.
pub fn run(config: WindowConfig) -> Result<(), Box<dyn Error>> {
    run_with(config, EmptyHandler)
}

/// Run the event loop with the window configuration and a handler.
pub fn run_with<H: RunnerHandler>(config: WindowConfig, handler: H) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    // 没有事件时等待, 避免忙轮询
    event_loop.set_control_flow(ControlFlow::Wait);

    let notifier = Notifier::new(WinitNotifier {
        proxy: event_loop.create_proxy(),
    });
    let mut app = RunnerApp {
        window: None,
        context: None,
        notifier,
        error: None,
        config,
        handler,
        modifiers: Modifiers::default(),
    };
    event_loop.run_app(&mut app)?;

    if let Some(error) = app.error {
        return Err(error);
    }

    Ok(())
}

// 空 handler: 0.0 的纯窗口路径, 不渲染.
struct EmptyHandler;

impl RunnerHandler for EmptyHandler {
    fn resumed(
        &mut self,
        _window: &Arc<Window>,
        _context: &WindowContext,
    ) -> Result<(), Box<dyn Error>> {
        Ok(())
    }

    fn event(
        &mut self,
        _context: &WindowContext,
        _event: Event,
    ) -> Result<EventResponse, Box<dyn Error>> {
        Ok(EventResponse::ignored())
    }

    fn redraw(&mut self, _context: &WindowContext) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
}

// 运行状态
struct RunnerApp<H> {
    // 窗口句柄
    window: Option<Arc<Window>>,
    // 窗口上下文; suspended 时释放
    context: Option<WindowContext>,
    // 跨线程唤醒
    notifier: Notifier,
    // 暂存错误, 交给上层 run 返回
    error: Option<Box<dyn Error>>,
    config: WindowConfig,
    handler: H,
    // 当前按下的修饰键, 键盘事件需要带上
    modifiers: Modifiers,
}

impl<H: RunnerHandler> ApplicationHandler<UserEvent> for RunnerApp<H> {
    // 应用进入可运行状态
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // 窗口只创建一次, Android 上 resumed 可能重复触发
        if self.window.is_some() {
            return;
        }

        // 设置窗口属性
        let size = self.config.size();
        let attributes = Window::default_attributes()
            .with_title(self.config.title())
            // 设置逻辑尺寸, 约束非法值, 若 core 中的 config 小于 1, 则约束到 1
            .with_inner_size(LogicalSize::new(size.width.max(1.0), size.height.max(1.0)))
            .with_resizable(self.config.resizable());

        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.error = Some(error.into());
                event_loop.exit();
                return;
            }
        };

        let viewport = Viewport::new(
            PhysicalSize::new(window.inner_size().width, window.inner_size().height),
            window.scale_factor(),
        );
        let context = WindowContext::new(WindowId::new(0), viewport, self.notifier.clone());

        if let Err(error) = self.handler.resumed(&window, &context) {
            self.error = Some(error);
            event_loop.exit();
            return;
        }

        window.request_redraw();
        self.context = Some(context);
        self.window = Some(window);
    }

    // 窗口事件
    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let (Some(window), Some(context)) = (self.window.as_ref(), self.context.as_mut()) else {
            return;
        };

        // 先更新 viewport, 再让 handler 看到事件
        match &event {
            WindowEvent::Resized(size) => context.set_viewport(Viewport::new(
                PhysicalSize::new(size.width, size.height),
                context.viewport().scale_factor(),
            )),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                context.set_viewport(Viewport::new(context.viewport().size(), *scale_factor));
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = map_modifiers(modifiers.state());
            }
            _ => {}
        }

        if let Some(event) = map_event(&event, context.viewport().scale_factor(), self.modifiers) {
            match self.handler.event(context, event) {
                Ok(response) => {
                    if response.is_redraw_requested() {
                        window.request_redraw();
                    }
                }
                Err(error) => {
                    self.error = Some(error);
                    event_loop.exit();
                    return;
                }
            }
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.handler.redraw(context) {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    // 跨线程唤醒
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::RequestRedraw => {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
        }
    }

    // 挂起时释放窗口句柄, 如后台运行. 通过 resumed 可重新创建窗口
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.handler.suspended();
        self.context = None;
        self.window = None;
    }
}

// 事件循环的自定义用户事件
#[derive(Clone, Copy, Debug)]
enum UserEvent {
    RequestRedraw,
}

// 把 core 的 Notifier 适配到 winit 的 proxy
#[derive(Clone)]
struct WinitNotifier {
    proxy: EventLoopProxy<UserEvent>,
}

impl NotifierBackend for WinitNotifier {
    fn request_redraw(&self) {
        // 事件循环已关闭时无法唤醒, 忽略即可
        let _ = self.proxy.send_event(UserEvent::RequestRedraw);
    }
}

// 把 winit 事件归一化成 core 事件; 返回 None 表示不需要交给引擎
fn map_event(event: &WindowEvent, scale_factor: f64, modifiers: Modifiers) -> Option<Event> {
    match event {
        WindowEvent::Resized(size) => {
            Some(Event::Resized(PhysicalSize::new(size.width, size.height)))
        }
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => Some(Event::ScaleFactorChanged {
            scale_factor: *scale_factor,
        }),
        WindowEvent::CloseRequested => Some(Event::CloseRequested),
        WindowEvent::Focused(focused) => Some(Event::Focused(*focused)),
        WindowEvent::CursorMoved { position, .. } => {
            let position = position.to_logical::<f64>(scale_factor);
            Some(Event::CursorMoved {
                position: Point::new(position.x, position.y),
            })
        }
        WindowEvent::CursorLeft { .. } => Some(Event::CursorLeft),
        WindowEvent::MouseInput { state, button, .. } => Some(Event::MouseInput {
            state: map_state(*state),
            button: map_button(*button),
        }),
        WindowEvent::MouseWheel { delta, .. } => Some(Event::MouseWheel {
            delta: map_wheel(delta, scale_factor),
        }),
        WindowEvent::KeyboardInput { event, .. } => Some(Event::KeyboardInput {
            key: map_key(&event.logical_key),
            state: map_state(event.state),
            repeat: event.repeat,
            modifiers,
        }),
        WindowEvent::ModifiersChanged(modifiers) => {
            Some(Event::ModifiersChanged(map_modifiers(modifiers.state())))
        }
        _ => None,
    }
}

fn map_state(state: WinitElementState) -> ElementState {
    match state {
        WinitElementState::Pressed => ElementState::Pressed,
        WinitElementState::Released => ElementState::Released,
    }
}

fn map_button(button: MouseButton) -> PointerButton {
    match button {
        MouseButton::Left => PointerButton::Left,
        MouseButton::Right => PointerButton::Right,
        MouseButton::Middle => PointerButton::Middle,
        MouseButton::Back => PointerButton::Back,
        MouseButton::Forward => PointerButton::Forward,
        MouseButton::Other(button) => PointerButton::Other(button),
    }
}

fn map_wheel(delta: &MouseScrollDelta, scale_factor: f64) -> WheelDelta {
    match delta {
        MouseScrollDelta::LineDelta(x, y) => WheelDelta::Lines {
            x: f64::from(*x),
            y: f64::from(*y),
        },
        MouseScrollDelta::PixelDelta(position) => {
            let position = position.to_logical::<f64>(scale_factor);
            WheelDelta::Pixels {
                x: position.x,
                y: position.y,
            }
        }
    }
}

fn map_modifiers(state: ModifiersState) -> Modifiers {
    Modifiers {
        shift: state.shift_key(),
        control: state.control_key(),
        alt: state.alt_key(),
        meta: state.super_key(),
    }
}

fn map_key(key: &WinitKey) -> Key {
    match key {
        WinitKey::Character(text) => Key::Character(text.to_string()),
        WinitKey::Named(named) => map_named(*named).map_or(Key::Unidentified, Key::Named),
        _ => Key::Unidentified,
    }
}

fn map_named(named: WinitNamedKey) -> Option<NamedKey> {
    match named {
        WinitNamedKey::Escape => Some(NamedKey::Escape),
        WinitNamedKey::Enter => Some(NamedKey::Enter),
        WinitNamedKey::Tab => Some(NamedKey::Tab),
        WinitNamedKey::Backspace => Some(NamedKey::Backspace),
        WinitNamedKey::Delete => Some(NamedKey::Delete),
        WinitNamedKey::Space => Some(NamedKey::Space),
        WinitNamedKey::ArrowLeft => Some(NamedKey::ArrowLeft),
        WinitNamedKey::ArrowRight => Some(NamedKey::ArrowRight),
        WinitNamedKey::ArrowUp => Some(NamedKey::ArrowUp),
        WinitNamedKey::ArrowDown => Some(NamedKey::ArrowDown),
        WinitNamedKey::Home => Some(NamedKey::Home),
        WinitNamedKey::End => Some(NamedKey::End),
        WinitNamedKey::PageUp => Some(NamedKey::PageUp),
        WinitNamedKey::PageDown => Some(NamedKey::PageDown),
        WinitNamedKey::Shift => Some(NamedKey::Shift),
        WinitNamedKey::Control => Some(NamedKey::Control),
        WinitNamedKey::Alt => Some(NamedKey::Alt),
        WinitNamedKey::Meta | WinitNamedKey::Super => Some(NamedKey::Meta),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalSize as WinitPhysicalSize;

    #[test]
    fn maps_resize() {
        let event = WindowEvent::Resized(WinitPhysicalSize::new(320, 200));
        let mapped = map_event(&event, 1.0, Modifiers::default()).expect("resize event should map");
        assert_eq!(mapped, Event::Resized(PhysicalSize::new(320, 200)));
    }

    #[test]
    fn maps_close_and_redraw() {
        assert_eq!(
            map_event(&WindowEvent::CloseRequested, 1.0, Modifiers::default()),
            Some(Event::CloseRequested)
        );
        assert_eq!(
            map_event(&WindowEvent::RedrawRequested, 1.0, Modifiers::default()),
            None
        );
    }

    #[test]
    fn maps_named_and_character_keys() {
        assert_eq!(
            map_key(&WinitKey::Named(WinitNamedKey::Escape)),
            Key::Named(NamedKey::Escape)
        );
        assert_eq!(
            map_key(&WinitKey::Character("a".into())),
            Key::Character("a".to_owned())
        );
    }
}
