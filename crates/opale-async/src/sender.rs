//! Cross-thread [`SignalSender`] delivering updates safely to `!Send` UI signals.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Weak;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use opale_reactive::{Signal, current_scope};

use crate::queue::{ChannelId, WakeQueue};
use crate::runtime::AsyncRuntimeInner;

enum SignalMsg<T> {
    Set(T),
    Update(Box<dyn FnOnce(&mut T) + Send + 'static>),
}

type ReceiverFn = Box<dyn FnMut(Box<dyn Any + Send>)>;

struct ReceiverEntry {
    alive: Arc<AtomicBool>,
    handler: ReceiverFn,
}

/// Thread-safe handle (`Clone + Send + Sync`) that pushes updates to a `!Send` UI [`Signal<T>`].
///
/// Created on the UI thread via [`create_signal_sender`](crate::create_signal_sender)
/// and bound to the active [`ScopeId`](opale_reactive::ScopeId). When that scope
/// is disposed, subsequent [`send`](Self::send) and [`update`](Self::update)
/// calls immediately return `false` without enqueuing stale work.
pub struct SignalSender<T> {
    id: ChannelId,
    alive: Arc<AtomicBool>,
    queue: WakeQueue,
    _marker: PhantomData<fn(T)>,
}

impl<T> Clone for SignalSender<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            alive: Arc::clone(&self.alive),
            queue: self.queue.clone(),
            _marker: PhantomData,
        }
    }
}

impl<T> fmt::Debug for SignalSender<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignalSender")
            .field("id", &self.id)
            .field("alive", &self.is_alive())
            .finish()
    }
}

impl<T> SignalSender<T> {
    /// Whether the target scope and receiver are still alive.
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }
}

impl<T: Send + 'static> SignalSender<T> {
    /// Queue a value replacement for the target UI signal and wake the UI loop.
    ///
    /// Returns `false` if the owning scope has already been disposed.
    pub fn send(&self, value: T) -> bool {
        if !self.alive.load(Ordering::Acquire) {
            return false;
        }
        self.queue
            .push_message(self.id, Box::new(SignalMsg::Set(value)));
        true
    }

    /// Queue an in-place mutation closure for the target UI signal and wake the UI loop.
    ///
    /// Returns `false` if the owning scope has already been disposed.
    pub fn update(&self, f: impl FnOnce(&mut T) + Send + 'static) -> bool {
        if !self.alive.load(Ordering::Acquire) {
            return false;
        }
        self.queue
            .push_message(self.id, Box::new(SignalMsg::Update(Box::new(f))));
        true
    }
}

pub(crate) struct SignalBridge {
    receivers: RefCell<HashMap<ChannelId, ReceiverEntry>>,
    next_id: Cell<u64>,
}

impl SignalBridge {
    pub(crate) fn new() -> Self {
        Self {
            receivers: RefCell::new(HashMap::new()),
            next_id: Cell::new(1),
        }
    }

    pub(crate) fn create_sender<T: Send + 'static>(
        &self,
        runtime_weak: Weak<AsyncRuntimeInner>,
        queue: WakeQueue,
        mut signal: Signal<T>,
    ) -> SignalSender<T> {
        let id = ChannelId(self.next_id.get());
        self.next_id.set(id.0.wrapping_add(1).max(1));

        let alive = Arc::new(AtomicBool::new(true));
        let handler: ReceiverFn = Box::new(move |payload: Box<dyn Any + Send>| {
            let Ok(msg) = payload.downcast::<SignalMsg<T>>() else {
                return;
            };
            match *msg {
                SignalMsg::Set(value) => {
                    let _ = signal.try_set(value);
                }
                SignalMsg::Update(f) => {
                    let _ = signal.try_update(f);
                }
            }
        });

        self.receivers.borrow_mut().insert(
            id,
            ReceiverEntry {
                alive: Arc::clone(&alive),
                handler,
            },
        );

        let cleanup_alive = Arc::clone(&alive);
        current_scope().on_cleanup(move || {
            cleanup_alive.store(false, Ordering::Release);
            if let Some(rt) = runtime_weak.upgrade() {
                rt.bridge.remove_receiver(id);
            }
        });

        SignalSender {
            id,
            alive,
            queue,
            _marker: PhantomData,
        }
    }

    pub(crate) fn remove_receiver(&self, id: ChannelId) {
        self.receivers.borrow_mut().remove(&id);
    }

    pub(crate) fn drain_messages(&self, queue: &WakeQueue) -> bool {
        let messages = queue.drain_messages();
        if messages.is_empty() {
            return false;
        }

        let mut handled_any = false;
        for (id, payload) in messages {
            // 取出接收项再释放 RefCell 借用, 避免 Effect 内创建/销毁新 sender 触发嵌套借用冲突.
            let Some(mut entry) = self.receivers.borrow_mut().remove(&id) else {
                continue;
            };
            if !entry.alive.load(Ordering::Acquire) {
                continue;
            }
            (entry.handler)(payload);
            handled_any = true;
            if entry.alive.load(Ordering::Acquire) {
                self.receivers.borrow_mut().insert(id, entry);
            }
        }
        handled_any
    }

    pub(crate) fn active_count(&self) -> usize {
        self.receivers.borrow().len()
    }
}
