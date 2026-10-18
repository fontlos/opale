//! Cross-thread wake-up handle for the host event loop.

use std::fmt;
use std::sync::Arc;

/// A host-provided backend that wakes the UI event loop from any thread.
pub trait WakeBackend: Send + Sync + 'static {
    /// Wake the UI event loop so it can process pending messages or tasks.
    fn wake(&self);
}

/// A cheap, cloneable, thread-safe handle used to wake the UI event loop.
///
/// Background workers and async platform services use `WakeHandle` after
/// pushing results onto a channel; the UI thread then drains the channel and
/// decides which windows need layout or redraw.
#[derive(Clone)]
pub struct WakeHandle(Arc<dyn WakeBackend>);

impl WakeHandle {
    /// Create a wake handle backed by a host implementation.
    pub fn new(backend: impl WakeBackend) -> Self {
        Self(Arc::new(backend))
    }

    /// Wake the UI event loop.
    pub fn wake(&self) {
        self.0.wake();
    }
}

impl fmt::Debug for WakeHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WakeHandle").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    use super::*;

    struct CounterBackend(Arc<AtomicUsize>);

    impl WakeBackend for CounterBackend {
        fn wake(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn wake_handle_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}

        assert_send_sync::<WakeHandle>();
    }

    #[test]
    fn wake_handle_can_be_cloned_and_called_from_worker_threads() {
        let count = Arc::new(AtomicUsize::new(0));
        let handle = WakeHandle::new(CounterBackend(Arc::clone(&count)));
        let worker_handle = handle.clone();

        let worker = thread::spawn(move || {
            worker_handle.wake();
        });
        handle.wake();
        worker.join().expect("worker thread should join cleanly");

        assert_eq!(count.load(Ordering::SeqCst), 2);
    }
}
