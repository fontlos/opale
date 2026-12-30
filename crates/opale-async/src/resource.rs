//! Reactive async query primitive ([`Resource<T>`] and [`create_resource`]) with
//! fine-grained separated `value` / `loading` signals and stale-while-revalidate refresh.

use std::fmt;
use std::future::Future;

use opale_reactive::{ReadSignal, Signal, batch, current_scope};

use crate::runner::LatestTaskRunner;
use crate::runtime::{AsyncRuntime, current_async_runtime};

/// A reactive async data loader with fine-grained separated [`value`](Self::value)
/// and [`loading`](Self::loading) signals.
///
/// Created via [`create_resource`], a `Resource<T>` automatically fetches on mount,
/// cancels stale requests when its reactive source changes, preserves the previous
/// value during [`reload`](Self::reload) (Stale-While-Revalidate), and cancels any
/// in-flight task when its owning [`ScopeId`](opale_reactive::ScopeId) is disposed.
///
/// ```compile_fail
/// use opale_async::Resource;
/// fn assert_send<T: Send>() {}
/// assert_send::<Resource<String>>();
/// ```
pub struct Resource<T: 'static> {
    runner: LatestTaskRunner<T>,
    reload_tick: Signal<u64>,
}

impl<T: 'static> Clone for Resource<T> {
    fn clone(&self) -> Self {
        Self {
            runner: self.runner.clone(),
            reload_tick: self.reload_tick,
        }
    }
}

impl<T: 'static> fmt::Debug for Resource<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.runner.fmt_debug("Resource", f)
    }
}

impl<T: 'static> Resource<T> {
    pub(crate) fn new<S, Fut>(
        async_rt: AsyncRuntime,
        source: impl Fn() -> S + 'static,
        mut fetcher: impl FnMut(S) -> Fut + 'static,
    ) -> Self
    where
        S: PartialEq + Clone + 'static,
        Fut: Future<Output = T> + 'static,
    {
        let owner_scope = current_scope();
        let runner = LatestTaskRunner::new(owner_scope);
        let reload_tick = owner_scope.create_signal(0_u64);

        let effect_runner = runner.clone();
        let mut last_run: Option<(S, u64)> = None;

        owner_scope.create_effect(move || {
            let key = source();
            let tick = reload_tick.get();

            // source 值未变且不是 reload() 触发时跳过冗余拉取.
            if let Some((ref prev_key, prev_tick)) = last_run
                && *prev_key == key
                && prev_tick == tick
            {
                return;
            }
            last_run = Some((key.clone(), tick));

            effect_runner.launch(&async_rt, || fetcher(key));
        });

        Self {
            runner,
            reload_tick,
        }
    }

    /// Read-only handle to the loaded data (`None` until first completion or after [`clear`](Self::clear)).
    ///
    /// Subscribing to `value()` is isolated from [`loading`](Self::loading): calling
    /// [`reload`](Self::reload) does not notify `value()` subscribers until new data arrives.
    pub fn value(&self) -> ReadSignal<Option<T>> {
        self.runner.value()
    }

    /// Read-only handle indicating whether a fetch is currently in flight.
    pub fn loading(&self) -> ReadSignal<bool> {
        self.runner.busy()
    }

    /// Tracked read of whether a fetch is currently in flight.
    pub fn is_loading(&self) -> bool {
        self.runner.is_busy()
    }

    /// Tracked clone of the current value, if loaded.
    pub fn get(&self) -> Option<T>
    where
        T: Clone,
    {
        self.runner.get()
    }

    /// Tracked borrow of the current value without cloning.
    pub fn with<R>(&self, f: impl FnOnce(Option<&T>) -> R) -> R {
        self.runner.with(f)
    }

    /// Re-run the fetcher with the current source while preserving existing data (Stale-While-Revalidate).
    ///
    /// Cancels any previous in-flight fetch. Safe no-op if the owning scope has been disposed.
    pub fn reload(&self) {
        if !self.runner.is_alive() {
            return;
        }
        let mut tick = self.reload_tick;
        tick.try_update(|n| *n = n.wrapping_add(1));
    }

    /// Clear the cached value to `None` without starting a new fetch.
    pub fn clear(&self) {
        self.runner.clear();
    }

    /// Clear the cached value to `None` and immediately start a fresh fetch in one reactive batch.
    pub fn reload_clear(&self) {
        if !self.runner.is_alive() {
            return;
        }
        batch(|| {
            self.clear();
            self.reload();
        });
    }

    /// Cancel any in-flight fetch and set [`loading`](Self::loading) back to `false`.
    pub fn cancel(&self) {
        self.runner.cancel();
    }
}

/// Create a reactive async [`Resource<T>`] bound to `current_scope()`.
///
/// The resource immediately runs `fetcher(source())` on mount, automatically cancels
/// stale requests and refetches whenever `source()` changes to a new value, and cleans
/// up automatically when the owning [`ScopeId`](opale_reactive::ScopeId) is disposed.
///
/// Requires an [`AsyncRuntime`] provided on the current reactive scope chain.
pub fn create_resource<S, T, Fut>(
    source: impl Fn() -> S + 'static,
    fetcher: impl FnMut(S) -> Fut + 'static,
) -> Resource<T>
where
    S: PartialEq + Clone + 'static,
    T: 'static,
    Fut: Future<Output = T> + 'static,
{
    current_async_runtime().create_resource(source, fetcher)
}
