//! Lightweight worker-thread offloading ([`spawn_blocking`]) with zero external dependencies.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread;

struct OneshotState<T> {
    value: Option<T>,
    closed: bool,
    waker: Option<Waker>,
}

/// Future returned by [`spawn_blocking`] resolving to `Some(T)` on completion,
/// or `None` if the background worker panicked before returning.
pub struct BlockingTask<T> {
    state: Arc<Mutex<OneshotState<T>>>,
}

impl<T> fmt::Debug for BlockingTask<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlockingTask").finish_non_exhaustive()
    }
}

impl<T> Future for BlockingTask<T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(value) = guard.value.take() {
            return Poll::Ready(Some(value));
        }
        if guard.closed {
            return Poll::Ready(None);
        }
        let needs_update = guard
            .waker
            .as_ref()
            .is_none_or(|existing| !existing.will_wake(cx.waker()));
        if needs_update {
            guard.waker = Some(cx.waker().clone());
        }
        Poll::Pending
    }
}

impl<T> Drop for BlockingTask<T> {
    fn drop(&mut self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.waker = None;
    }
}

struct PanicGuard<T> {
    state: Arc<Mutex<OneshotState<T>>>,
    completed: bool,
}

impl<T> Drop for PanicGuard<T> {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        // 工作线程 panic 时关闭通道并唤醒等待任务返回 None, 避免 UI 侧永久挂起.
        let waker = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.closed = true;
            guard.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// Run a synchronous closure `f` on a background OS thread and await its result.
///
/// Spawns one dedicated OS thread per invocation to avoid global mutable worker-pool
/// singletons; suitable for occasional blocking I/O or on-demand actions (for high-frequency
/// parallel fan-out, dispatch into an application-owned pool and bridge results back with
/// [`SignalSender`](crate::SignalSender)).
///
/// When `f` completes, the awaiting task's [`Waker`] is notified automatically
/// (waking Opale's UI event loop when awaited inside [`spawn_local`](crate::spawn_local)).
/// Returns `None` if the worker thread panics or cannot be spawned.
pub fn spawn_blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> BlockingTask<T> {
    let state = Arc::new(Mutex::new(OneshotState {
        value: None,
        closed: false,
        waker: None,
    }));
    let worker_state = Arc::clone(&state);

    let spawn_result = thread::Builder::new()
        .name("opale-blocking".to_owned())
        .spawn(move || {
            let mut panic_guard = PanicGuard {
                state: Arc::clone(&worker_state),
                completed: false,
            };
            let result = f();
            let waker = {
                let mut guard = worker_state.lock().unwrap_or_else(|e| e.into_inner());
                guard.value = Some(result);
                guard.closed = true;
                guard.waker.take()
            };
            panic_guard.completed = true;
            if let Some(waker) = waker {
                waker.wake();
            }
        });

    if spawn_result.is_err() {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        guard.closed = true;
    }

    BlockingTask { state }
}
