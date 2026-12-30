//! Thread-safe [`WakeQueue`] bridging background producers to the UI event loop.

use std::any::Any;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use opale_platform::WakeHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ChannelId(pub(crate) u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TaskId(pub(crate) u64);

struct QueueInner {
    wake: Option<WakeHandle>,
    messages: VecDeque<(ChannelId, Box<dyn Any + Send>)>,
    ready_tasks: VecDeque<TaskId>,
}

/// Thread-safe queue delivering cross-thread signal payloads and ready task wakeups.
#[derive(Clone)]
pub(crate) struct WakeQueue {
    inner: Arc<Mutex<QueueInner>>,
}

impl WakeQueue {
    pub(crate) fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(QueueInner {
                wake: None,
                messages: VecDeque::new(),
                ready_tasks: VecDeque::new(),
            })),
        }
    }

    /// Attach a host [`WakeHandle`], immediately waking the host if work queued during startup.
    pub(crate) fn attach_wake(&self, wake: WakeHandle) {
        let has_pending = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.wake = Some(wake.clone());
            !guard.messages.is_empty() || !guard.ready_tasks.is_empty()
        };
        if has_pending {
            wake.wake();
        }
    }

    pub(crate) fn push_message(&self, id: ChannelId, payload: Box<dyn Any + Send>) {
        // 先入队再释放互斥锁, 绝不在持锁期间调用 wake.wake() 避免与宿主事件循环锁倒置.
        let wake = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.messages.push_back((id, payload));
            guard.wake.clone()
        };
        if let Some(handle) = wake {
            handle.wake();
        }
    }

    pub(crate) fn push_ready_task(&self, id: TaskId) {
        let wake = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.ready_tasks.push_back(id);
            guard.wake.clone()
        };
        if let Some(handle) = wake {
            handle.wake();
        }
    }

    pub(crate) fn drain_messages(&self) -> VecDeque<(ChannelId, Box<dyn Any + Send>)> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut guard.messages)
    }

    pub(crate) fn drain_ready_tasks(&self) -> VecDeque<TaskId> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut guard.ready_tasks)
    }
}
