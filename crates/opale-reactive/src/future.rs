//! Zero-dependency async [`SignalChanged`] future returned by [`Signal::changed`](crate::Signal::changed).

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::rc::Weak;
use std::task::{Context, Poll};

use crate::arena::SlotKey;
use crate::runtime::RuntimeInner;

/// A `!Send` future resolving to `true` on the next write to its [`Signal`](crate::Signal),
/// or `false` if the signal or its [`ReactiveRuntime`](crate::ReactiveRuntime) is disposed.
///
/// Dropping `SignalChanged` automatically unregisters its waker with zero leaks.
///
/// ```compile_fail
/// use opale_reactive::SignalChanged;
/// fn assert_send<T: Send>() {}
/// assert_send::<SignalChanged>();
/// ```
///
/// ```compile_fail
/// use opale_reactive::SignalChanged;
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<SignalChanged>();
/// ```
pub struct SignalChanged {
    runtime: Weak<RuntimeInner>,
    key: SlotKey,
    observed_version: Option<u64>,
    sub_id: Option<u64>,
}

impl SignalChanged {
    pub(crate) fn new(runtime: Weak<RuntimeInner>, key: SlotKey, observed_version: u64) -> Self {
        Self {
            runtime,
            key,
            observed_version: Some(observed_version),
            sub_id: None,
        }
    }

    pub(crate) fn disposed(key: SlotKey) -> Self {
        Self {
            runtime: Weak::new(),
            key,
            observed_version: None,
            sub_id: None,
        }
    }
}

impl fmt::Debug for SignalChanged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignalChanged")
            .field("key", &self.key)
            .field("observed_version", &self.observed_version)
            .finish()
    }
}

impl Future for SignalChanged {
    type Output = bool;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Some(observed) = self.observed_version else {
            return Poll::Ready(false);
        };
        let Some(rt) = self.runtime.upgrade() else {
            self.sub_id = None;
            return Poll::Ready(false);
        };

        let current_version = rt.signals.borrow().get(self.key).map(|slot| slot.version);
        match current_version {
            None => {
                if let Some(id) = self.sub_id.take() {
                    rt.wakers.unregister(self.key, id);
                }
                Poll::Ready(false)
            }
            Some(version) if version != observed => {
                if let Some(id) = self.sub_id.take() {
                    rt.wakers.unregister(self.key, id);
                }
                Poll::Ready(true)
            }
            Some(_) => {
                rt.wakers.register(self.key, &mut self.sub_id, cx.waker());
                Poll::Pending
            }
        }
    }
}

impl Drop for SignalChanged {
    fn drop(&mut self) {
        // 持有 Weak<RuntimeInner> 使 Drop 在 ReactiveRuntime::enter 之外也能安全退订 Waker.
        if let Some(id) = self.sub_id.take()
            && let Some(rt) = self.runtime.upgrade()
        {
            rt.wakers.unregister(self.key, id);
        }
    }
}
