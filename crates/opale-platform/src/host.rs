//! Platform host driver ([`Host`]) and event-loop callback ([`HostHandler`]) contracts.

use std::error::Error;
use std::sync::Arc;

use crate::command::HostCommand;
use crate::event::PlatformEvent;
use crate::wake::WakeHandle;
use crate::window::{NativeWindow, Viewport, WindowDescriptor, WindowId};

/// Default identifier assigned to the initial window created by a [`Host`] on startup.
pub const INITIAL_WINDOW_ID: WindowId = WindowId::new(1);

/// Application callbacks invoked by a [`Host`] event loop.
///
/// All methods execute on the UI thread and communicate purely through
/// `opale-platform` types, keeping upper layers decoupled from concrete
/// windowing backends (such as `winit`, web DOM, or embedded hosts).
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

/// Pluggable platform host driving window lifecycles and the OS event loop.
///
/// Implementations (such as `WinitHost`, web hosts, or headless test harnesses)
/// own the platform event loop and drive a [`HostHandler`] via control inversion.
pub trait Host {
    /// Start the host event loop with an initial window descriptor and drive `handler`.
    fn run<H: HostHandler>(
        self,
        initial_window: WindowDescriptor,
        handler: H,
    ) -> Result<(), Box<dyn Error>>;
}

/// Fallback [`Host`] used when no concrete host backend feature is enabled.
///
/// Calling [`Host::run`] returns a descriptive error reminding the caller to
/// enable a host feature (e.g. `host-winit`) or supply a custom [`Host`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopHost;

impl NoopHost {
    /// Create a [`NoopHost`] placeholder.
    pub const fn new() -> Self {
        Self
    }
}

impl Host for NoopHost {
    fn run<H: HostHandler>(
        self,
        _initial_window: WindowDescriptor,
        _handler: H,
    ) -> Result<(), Box<dyn Error>> {
        Err("no host backend configured: enable feature `host-winit` or pass a custom `Host` via `App::with_host` / `App::with_backend`".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyHandler;

    impl HostHandler for DummyHandler {
        fn on_window_surface_created(
            &mut self,
            _window_id: WindowId,
            _window: Arc<dyn NativeWindow>,
            _viewport: Viewport,
        ) -> Result<(), Box<dyn Error>> {
            Ok(())
        }

        fn on_window_surface_destroyed(&mut self, _window_id: WindowId) {}

        fn on_event(
            &mut self,
            _event: PlatformEvent,
            _commands: &mut Vec<HostCommand>,
        ) -> Result<(), Box<dyn Error>> {
            Ok(())
        }

        fn on_redraw(
            &mut self,
            _window_id: WindowId,
            _viewport: Viewport,
        ) -> Result<(), Box<dyn Error>> {
            Ok(())
        }
    }

    #[test]
    fn noop_host_reports_missing_backend_error() {
        let err = NoopHost::new()
            .run(WindowDescriptor::default(), DummyHandler)
            .expect_err("NoopHost should report missing host backend");
        assert!(err.to_string().contains("host-winit"));
    }
}
