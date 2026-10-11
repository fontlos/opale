//! Platform-independent wake-up notifications.

// TODO(T5, 任务): 当前只有 request_redraw; 后台任务/异步需要 wake (channel + proxy).

use std::fmt;
use std::sync::Arc;

/// A backend that can schedule a redraw from any thread.
///
/// The runner owns the concrete implementation; the engine only sees
/// [`Notifier`]. Implementations must be safe to call from worker threads.
pub trait NotifierBackend: Send + Sync + 'static {
    /// Ask the event loop to request a redraw.
    fn request_redraw(&self);
}

/// A cheap, cloneable handle used to wake the UI thread.
#[derive(Clone)]
pub struct Notifier(Arc<dyn NotifierBackend>);

impl Notifier {
    /// Create a notifier from a backend.
    pub fn new(backend: impl NotifierBackend) -> Self {
        Self(Arc::new(backend))
    }

    /// Ask the event loop to request a redraw.
    pub fn request_redraw(&self) {
        self.0.request_redraw();
    }
}

impl fmt::Debug for Notifier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Notifier").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[derive(Clone)]
    struct Counter(Arc<AtomicUsize>);

    impl NotifierBackend for Counter {
        fn request_redraw(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn clones_share_the_backend() {
        let count = Arc::new(AtomicUsize::new(0));
        let notifier = Notifier::new(Counter(count.clone()));
        let clone = notifier.clone();

        notifier.request_redraw();
        clone.request_redraw();

        assert_eq!(count.load(Ordering::Relaxed), 2);
    }
}
