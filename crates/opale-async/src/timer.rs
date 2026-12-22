//! Zero-thread host-driven [`Sleep`] timer future backed by [`HostCommand::ScheduleTimer`].

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::rc::Weak;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use opale_platform::HostCommand;
use opale_platform::command::TimerId;

use crate::runtime::AsyncRuntimeInner;

struct TimerEntry {
    fired: bool,
    waker: Option<Waker>,
}

/// A `!Send` future that completes after a duration managed by the platform host timer.
///
/// Dropping a pending `Sleep` automatically emits [`HostCommand::CancelTimer`] so
/// cancelled debounces or unmounted scopes leak zero host timers.
///
/// ```compile_fail
/// use opale_async::Sleep;
/// fn assert_send<T: Send>() {}
/// assert_send::<Sleep>();
/// ```
pub struct Sleep {
    id: Option<TimerId>,
    runtime: Weak<AsyncRuntimeInner>,
    _not_send_sync: PhantomData<*const ()>,
}

impl Sleep {
    pub(crate) fn ready() -> Self {
        Self {
            id: None,
            runtime: Weak::new(),
            _not_send_sync: PhantomData,
        }
    }

    pub(crate) fn pending(id: TimerId, runtime: Weak<AsyncRuntimeInner>) -> Self {
        Self {
            id: Some(id),
            runtime,
            _not_send_sync: PhantomData,
        }
    }
}

impl fmt::Debug for Sleep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sleep").field("id", &self.id).finish()
    }
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let Some(id) = self.id else {
            return Poll::Ready(());
        };
        let Some(rt) = self.runtime.upgrade() else {
            self.id = None;
            return Poll::Ready(());
        };

        let mut timers = rt.timers.entries.borrow_mut();
        match timers.get_mut(&id) {
            None => {
                self.id = None;
                Poll::Ready(())
            }
            Some(entry) if entry.fired => {
                timers.remove(&id);
                self.id = None;
                Poll::Ready(())
            }
            Some(entry) => {
                let needs_update = entry
                    .waker
                    .as_ref()
                    .is_none_or(|existing| !existing.will_wake(cx.waker()));
                if needs_update {
                    entry.waker = Some(cx.waker().clone());
                }
                Poll::Pending
            }
        }
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        if let Some(id) = self.id.take()
            && let Some(rt) = self.runtime.upgrade()
        {
            rt.timers.cancel_timer(id);
        }
    }
}

pub(crate) struct TimerDriver {
    entries: RefCell<HashMap<TimerId, TimerEntry>>,
    commands: RefCell<Vec<HostCommand>>,
    next_id: Cell<u64>,
}

impl TimerDriver {
    pub(crate) fn new() -> Self {
        Self {
            entries: RefCell::new(HashMap::new()),
            commands: RefCell::new(Vec::new()),
            next_id: Cell::new(1),
        }
    }

    pub(crate) fn schedule(&self, duration: Duration, runtime: Weak<AsyncRuntimeInner>) -> Sleep {
        if duration.is_zero() {
            return Sleep::ready();
        }
        let id = TimerId::new(self.next_id.get());
        self.next_id.set(id.get().wrapping_add(1).max(1));

        self.entries.borrow_mut().insert(
            id,
            TimerEntry {
                fired: false,
                waker: None,
            },
        );
        self.commands.borrow_mut().push(HostCommand::ScheduleTimer {
            id,
            after: duration,
        });

        Sleep::pending(id, runtime)
    }

    pub(crate) fn fire(&self, id: TimerId) -> bool {
        let waker = {
            let mut entries = self.entries.borrow_mut();
            let Some(entry) = entries.get_mut(&id) else {
                return false;
            };
            entry.fired = true;
            entry.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        true
    }

    pub(crate) fn cancel_timer(&self, id: TimerId) {
        let removed = self.entries.borrow_mut().remove(&id);
        if removed.is_some_and(|entry| !entry.fired) {
            self.commands
                .borrow_mut()
                .push(HostCommand::CancelTimer(id));
        }
    }

    pub(crate) fn drain_commands(&self, out: &mut Vec<HostCommand>) {
        let mut pending = self.commands.borrow_mut();
        out.append(&mut pending);
    }

    pub(crate) fn active_count(&self) -> usize {
        self.entries.borrow().len()
    }
}
