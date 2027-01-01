//! The winit host adapter for Opale.
//!
//! This crate bridges `winit` and [`opale_platform`] exclusively: it translates
//! OS events into [`opale_platform::PlatformEvent`] values, executes
//! [`opale_platform::HostCommand`] outputs, and exposes native windows as
//! `Arc<dyn NativeWindow>` ([`opale_platform::NativeWindow`]) without leaking
//! any `winit` types to upper layers.

mod event;
mod host;
mod keymap;

use std::error::Error;

use opale_platform::wake::WakeBackend;
use opale_platform::{WakeHandle, WindowDescriptor};
use winit::event_loop::{ControlFlow, EventLoop, EventLoopProxy};

pub use opale_platform::{Host, HostHandler, INITIAL_WINDOW_ID};

use host::WinitApp;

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

/// Pluggable [`Host`] implementation backed by `winit`.
#[derive(Clone, Copy, Debug, Default)]
pub struct WinitHost;

impl WinitHost {
    /// Create a new `winit` platform host.
    pub const fn new() -> Self {
        Self
    }
}

impl Host for WinitHost {
    fn run<H: HostHandler>(
        self,
        initial_window: WindowDescriptor,
        handler: H,
    ) -> Result<(), Box<dyn Error>> {
        run_with(initial_window, handler)
    }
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

    let mut host = WinitApp::new(initial_window, handler);
    event_loop.run_app(&mut host)?;

    if let Some(error) = host.take_error() {
        return Err(error);
    }

    Ok(())
}
