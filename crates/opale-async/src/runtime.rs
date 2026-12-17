//! Owned UI-thread [`AsyncRuntime`] and ergonomic scope-aware free functions.

use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Duration;

use opale_platform::command::TimerId;
use opale_platform::{HostCommand, WakeHandle};
use opale_reactive::{ScopeId, Signal, use_context};

use crate::action::Action;
use crate::executor::{LocalExecutor, TaskHandle};
use crate::queue::WakeQueue;
use crate::resource::Resource;
use crate::sender::{SignalBridge, SignalSender};
use crate::timer::{Sleep, TimerDriver};

// 单次 pump 循环上限, 防止无限自唤醒 Future 导致 UI 事件循环活锁.
const MAX_PUMP_ROUNDS: usize = 64;

pub(crate) struct AsyncRuntimeInner {
    pub(crate) queue: WakeQueue,
    pub(crate) bridge: SignalBridge,
    pub(crate) executor: LocalExecutor,
    pub(crate) timers: TimerDriver,
}

/// Owned, single-threaded (`!Send`) UI async runtime coordinating cross-thread
/// [`SignalSender`] delivery, local [`Future`] tasks, and host-backed timers.
///
/// Provide an [`AsyncRuntime`] on the root [`ScopeId`](opale_reactive::ScopeId)
/// (done automatically by `opale::App`) so free functions [`create_signal_sender`],
/// [`spawn_local`], and [`sleep`] work anywhere inside mounted views.
///
/// ```compile_fail
/// use opale_async::AsyncRuntime;
/// fn assert_send<T: Send>() {}
/// assert_send::<AsyncRuntime>();
/// ```
#[derive(Clone)]
pub struct AsyncRuntime {
    inner: Rc<AsyncRuntimeInner>,
    _not_send_sync: PhantomData<*const ()>,
}

impl AsyncRuntime {
    /// Create a fresh isolated async runtime with no global state.
    pub fn new() -> Self {
        Self {
            inner: Rc::new(AsyncRuntimeInner {
                queue: WakeQueue::new(),
                bridge: SignalBridge::new(),
                executor: LocalExecutor::new(),
                timers: TimerDriver::new(),
            }),
            _not_send_sync: PhantomData,
        }
    }

    /// Attach the platform host's [`WakeHandle`].
    ///
    /// If background producers already queued messages or tasks before the host
    /// became ready, this triggers an immediate wake so nothing is lost.
    pub fn attach_wake(&self, wake: WakeHandle) {
        self.inner.queue.attach_wake(wake);
    }

    /// Notify this runtime that the host fired `id` (`PlatformEvent::TimerFired`).
    pub fn fire_timer(&self, id: TimerId) -> bool {
        self.inner.timers.fire(id)
    }

    /// Drain cross-thread signal messages, poll ready local tasks until quiescent
    /// (up to a bounded round cap), and append emitted timer [`HostCommand`]s to `commands`.
    ///
    /// Call this inside `ReactiveRuntime::batch(|| ...)` so all resulting signal
    /// mutations coalesce into one glitch-free reactive flush.
    ///
    /// Returns `true` if any cross-thread message or async task ran.
    pub fn pump(&self, commands: &mut Vec<HostCommand>) -> bool {
        let mut did_work = false;
        for _ in 0..MAX_PUMP_ROUNDS {
            let did_msg = self.inner.bridge.drain_messages(&self.inner.queue);
            let did_task = self.inner.executor.poll_ready(&self.inner.queue);
            if !did_msg && !did_task {
                break;
            }
            did_work = true;
        }
        self.inner.timers.drain_commands(commands);
        did_work
    }

    /// Create a thread-safe [`SignalSender<T>`] bound to `current_scope()`.
    pub fn create_signal_sender<T: Send + 'static>(&self, signal: Signal<T>) -> SignalSender<T> {
        self.inner.bridge.create_sender(
            Rc::downgrade(&self.inner),
            self.inner.queue.clone(),
            signal,
        )
    }

    /// Spawn a `!Send` UI-thread task bound to `current_scope()` (auto-cancelled on dispose).
    pub fn spawn_local(&self, future: impl Future<Output = ()> + 'static) -> TaskHandle {
        self.inner
            .executor
            .spawn(Rc::downgrade(&self.inner), &self.inner.queue, future)
    }

    pub(crate) fn spawn_in_scope(
        &self,
        owner_scope: ScopeId,
        register_cleanup: bool,
        future: impl Future<Output = ()> + 'static,
    ) -> TaskHandle {
        self.inner.executor.spawn_in_scope(
            owner_scope,
            register_cleanup,
            Rc::downgrade(&self.inner),
            &self.inner.queue,
            future,
        )
    }

    /// Create a reactive async [`Resource<T>`] bound to `current_scope()` and driven by this runtime.
    pub fn create_resource<S, T, Fut>(
        &self,
        source: impl Fn() -> S + 'static,
        fetcher: impl FnMut(S) -> Fut + 'static,
    ) -> Resource<T>
    where
        S: PartialEq + Clone + 'static,
        T: 'static,
        Fut: Future<Output = T> + 'static,
    {
        Resource::new(self.clone(), source, fetcher)
    }

    /// Create an imperative async [`Action<I, O>`] bound to `current_scope()` and driven by this runtime.
    pub fn create_action<I, O, Fut>(&self, handler: impl Fn(I) -> Fut + 'static) -> Action<I, O>
    where
        I: 'static,
        O: 'static,
        Fut: Future<Output = O> + 'static,
    {
        Action::new(self.clone(), handler)
    }

    /// Create a host-backed [`Sleep`] future completing after `duration`.
    pub fn sleep(&self, duration: Duration) -> Sleep {
        self.inner
            .timers
            .schedule(duration, Rc::downgrade(&self.inner))
    }

    /// Number of currently pending UI-thread async tasks.
    pub fn active_task_count(&self) -> usize {
        self.inner.executor.active_count()
    }

    /// Number of live cross-thread [`SignalSender`] receivers.
    pub fn active_sender_count(&self) -> usize {
        self.inner.bridge.active_count()
    }

    /// Number of active host timers awaiting completion.
    pub fn active_timer_count(&self) -> usize {
        self.inner.timers.active_count()
    }
}

impl Default for AsyncRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for AsyncRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AsyncRuntime")
            .field("active_tasks", &self.active_task_count())
            .field("active_senders", &self.active_sender_count())
            .field("active_timers", &self.active_timer_count())
            .finish()
    }
}

pub(crate) fn current_async_runtime() -> AsyncRuntime {
    use_context::<AsyncRuntime>().unwrap_or_else(|| {
        panic!("AsyncRuntime not found in reactive context; provide AsyncRuntime on root scope")
    })
}

/// Create a thread-safe [`SignalSender<T>`] targeting `signal`, bound to `current_scope()`.
///
/// Requires an [`AsyncRuntime`] provided on the current reactive scope chain.
pub fn create_signal_sender<T: Send + 'static>(signal: Signal<T>) -> SignalSender<T> {
    current_async_runtime().create_signal_sender(signal)
}

/// Spawn a `!Send` UI-thread async task bound to `current_scope()`.
///
/// The task is automatically cancelled when the owning [`ScopeId`](opale_reactive::ScopeId)
/// is disposed, and can also be cancelled early via [`TaskHandle::cancel`].
pub fn spawn_local(future: impl Future<Output = ()> + 'static) -> TaskHandle {
    current_async_runtime().spawn_local(future)
}

/// Sleep asynchronously for `duration` using the platform host timer (zero extra threads).
///
/// Dropping the returned [`Sleep`] future cancels the host timer automatically.
pub fn sleep(duration: Duration) -> Sleep {
    current_async_runtime().sleep(duration)
}
