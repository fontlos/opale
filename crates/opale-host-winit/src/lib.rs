//! The winit host adapter for Opale.
//!
//! This crate bridges `winit` and [`opale_platform`] exclusively: it translates
//! OS events into [`PlatformEvent`] values, executes [`HostCommand`] outputs,
//! and exposes native windows as [`Arc<dyn NativeWindow>`] without leaking any
//! `winit` types to upper layers.

mod event;
mod host;
mod keymap;

use std::error::Error;
use std::sync::Arc;

use opale_platform::wake::WakeBackend;
use opale_platform::{
    HostCommand, NativeWindow, PlatformEvent, Viewport, WakeHandle, WindowDescriptor, WindowId,
};
use winit::event_loop::{ControlFlow, EventLoop, EventLoopProxy};

use host::WinitHost;

/// Default identifier assigned to the initial window created on startup.
pub const INITIAL_WINDOW_ID: WindowId = WindowId::new(1);

#[derive(Clone, Copy, Debug)]
pub(crate) enum UserEvent {
    Wake,
}

struct WinitWakeBackend {
    proxy: EventLoopProxy<UserEvent>,
}

impl WakeBackend for WinitWakeBackend {
    fn wake(&self) {
        // 事件循环退出后发送失败属于正常现象, 忽略即可.
        let _ = self.proxy.send_event(UserEvent::Wake);
    }
}

/// Application callbacks invoked by the winit host.
///
/// All methods execute on the UI thread and communicate purely through
/// `opale-platform` types.
pub trait HostHandler {
    /// Called once before the event loop starts, supplying a cross-thread wake handle.
    fn on_ready(&mut self, _wake: WakeHandle) {}

    /// Called after a native OS window has been created and is ready for surface creation.
    fn on_window_surface_created(
        &mut self,
        window_id: WindowId,
        window: Arc<dyn NativeWindow>,
        viewport: Viewport,
    ) -> Result<(), Box<dyn Error>>;

    /// Called before a native OS window is dropped (e.g. close or app suspension).
    fn on_window_surface_destroyed(&mut self, window_id: WindowId);

    /// Deliver a normalized platform event and collect commands for the host to execute.
    fn on_event(
        &mut self,
        event: PlatformEvent,
        commands: &mut Vec<HostCommand>,
    ) -> Result<(), Box<dyn Error>>;

    /// Render and present a frame for `window_id`.
    fn on_redraw(&mut self, window_id: WindowId, viewport: Viewport) -> Result<(), Box<dyn Error>>;
}

/// Run the winit event loop with an initial window descriptor and a [`HostHandler`].
pub fn run_with<H: HostHandler>(
    initial_window: WindowDescriptor,
    mut handler: H,
) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    // 没有活跃定时器时阻塞等待事件, 避免空转耗电.
    event_loop.set_control_flow(ControlFlow::Wait);

    let wake = WakeHandle::new(WinitWakeBackend {
        proxy: event_loop.create_proxy(),
    });
    handler.on_ready(wake);

    let mut host = WinitHost::new(initial_window, handler);
    event_loop.run_app(&mut host)?;

    if let Some(error) = host.take_error() {
        return Err(error);
    }

    Ok(())
}
