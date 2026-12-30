//! Single-threaded UI [`LocalExecutor`] and scope-bound [`TaskHandle`].

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::rc::Weak;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Wake, Waker};

use opale_reactive::{ScopeId, current_scope};

use crate::queue::{TaskId, WakeQueue};
use crate::runtime::AsyncRuntimeInner;

struct TaskSlot {
    owner_scope: ScopeId,
    future: Pin<Box<dyn Future<Output = ()>>>,
    alive: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    // 在 spawn 时一次性构造并缓存 Waker, 让 SignalChanged / Sleep 的 Waker::will_wake() 真正命中.
    waker: Waker,
}

struct TaskWaker {
    id: TaskId,
    alive: Arc<AtomicBool>,
    queue: WakeQueue,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if self.alive.load(Ordering::Acquire) {
            self.queue.push_ready_task(self.id);
        }
    }
}

/// A handle to a UI-thread local async task spawned via [`spawn_local`](crate::spawn_local).
///
/// Tasks are automatically cancelled when their owning [`ScopeId`](opale_reactive::ScopeId)
/// is disposed; calling [`cancel`](Self::cancel) aborts the task early and drops its future.
///
/// ```compile_fail
/// use opale_async::TaskHandle;
/// fn assert_send<T: Send>() {}
/// assert_send::<TaskHandle>();
/// ```
#[derive(Clone)]
pub struct TaskHandle {
    id: TaskId,
    alive: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    runtime: Weak<AsyncRuntimeInner>,
}

impl TaskHandle {
    /// Cancel this task immediately, dropping its underlying future if still pending.
    pub fn cancel(&self) {
        self.alive.store(false, Ordering::Release);
        if let Some(rt) = self.runtime.upgrade() {
            rt.executor.remove_task(self.id);
        }
    }

    /// Whether this task has already run to completion.
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// Whether this task was cancelled before finishing.
    pub fn is_cancelled(&self) -> bool {
        !self.alive.load(Ordering::Acquire) && !self.is_finished()
    }
}

impl fmt::Debug for TaskHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TaskHandle")
            .field("id", &self.id)
            .field("finished", &self.is_finished())
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

impl PartialEq for TaskHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && Weak::ptr_eq(&self.runtime, &other.runtime)
    }
}

impl Eq for TaskHandle {}

pub(crate) struct LocalExecutor {
    tasks: RefCell<HashMap<TaskId, TaskSlot>>,
    // 按 ScopeId 聚合活跃任务, 每个作用域至多注册一条 on_cleanup 闭包, 彻底杜绝长生命周期作用域泄漏.
    scope_tasks: RefCell<HashMap<ScopeId, Vec<TaskId>>>,
    registered_scopes: RefCell<HashSet<ScopeId>>,
    next_id: Cell<u64>,
}

impl LocalExecutor {
    pub(crate) fn new() -> Self {
        Self {
            tasks: RefCell::new(HashMap::new()),
            scope_tasks: RefCell::new(HashMap::new()),
            registered_scopes: RefCell::new(HashSet::new()),
            next_id: Cell::new(1),
        }
    }

    pub(crate) fn spawn(
        &self,
        runtime_weak: Weak<AsyncRuntimeInner>,
        queue: &WakeQueue,
        future: impl Future<Output = ()> + 'static,
    ) -> TaskHandle {
        self.spawn_in_scope(current_scope(), runtime_weak, queue, future)
    }

    pub(crate) fn spawn_in_scope(
        &self,
        owner_scope: ScopeId,
        runtime_weak: Weak<AsyncRuntimeInner>,
        queue: &WakeQueue,
        future: impl Future<Output = ()> + 'static,
    ) -> TaskHandle {
        let id = TaskId(self.next_id.get());
        self.next_id.set(id.0.wrapping_add(1).max(1));

        let alive = Arc::new(AtomicBool::new(true));
        let finished = Arc::new(AtomicBool::new(false));
        let waker: Waker = Arc::new(TaskWaker {
            id,
            alive: Arc::clone(&alive),
            queue: queue.clone(),
        })
        .into();

        let slot = TaskSlot {
            owner_scope,
            future: Box::pin(future),
            alive: Arc::clone(&alive),
            finished: Arc::clone(&finished),
            waker,
        };

        self.tasks.borrow_mut().insert(id, slot);
        self.scope_tasks
            .borrow_mut()
            .entry(owner_scope)
            .or_default()
            .push(id);

        if self.registered_scopes.borrow_mut().insert(owner_scope) {
            let cleanup_rt = Weak::clone(&runtime_weak);
            owner_scope.on_cleanup(move || {
                if let Some(rt) = cleanup_rt.upgrade() {
                    rt.executor.cancel_scope(owner_scope);
                }
            });
        }

        queue.push_ready_task(id);

        TaskHandle {
            id,
            alive,
            finished,
            runtime: runtime_weak,
        }
    }

    fn untrack_scope_task(&self, owner_scope: ScopeId, id: TaskId) {
        let mut scope_tasks = self.scope_tasks.borrow_mut();
        if let Some(list) = scope_tasks.get_mut(&owner_scope) {
            list.retain(|&task_id| task_id != id);
            if list.is_empty() {
                scope_tasks.remove(&owner_scope);
            }
        }
    }

    fn cancel_scope(&self, scope: ScopeId) {
        self.registered_scopes.borrow_mut().remove(&scope);
        let task_ids = self.scope_tasks.borrow_mut().remove(&scope);
        let Some(task_ids) = task_ids else {
            return;
        };
        let removed: Vec<TaskSlot> = {
            let mut tasks = self.tasks.borrow_mut();
            task_ids
                .into_iter()
                .filter_map(|id| {
                    let slot = tasks.remove(&id)?;
                    slot.alive.store(false, Ordering::Release);
                    Some(slot)
                })
                .collect()
        };
        drop(removed);
    }

    pub(crate) fn remove_task(&self, id: TaskId) {
        // 取出后再 drop Future, 避免 Future::drop 内部重入访问 executor 产生 RefCell 冲突.
        let removed = self.tasks.borrow_mut().remove(&id);
        if let Some(slot) = removed {
            self.untrack_scope_task(slot.owner_scope, id);
            drop(slot);
        }
    }

    pub(crate) fn poll_ready(&self, queue: &WakeQueue) -> bool {
        let ready = queue.drain_ready_tasks();
        if ready.is_empty() {
            return false;
        }

        let mut polled_any = false;
        let mut seen = HashSet::with_capacity(ready.len());

        for id in ready {
            if !seen.insert(id) {
                continue;
            }
            let Some(mut slot) = self.tasks.borrow_mut().remove(&id) else {
                continue;
            };
            if !slot.alive.load(Ordering::Acquire) || !slot.owner_scope.is_alive() {
                self.untrack_scope_task(slot.owner_scope, id);
                drop(slot);
                continue;
            }

            let mut cx = Context::from_waker(&slot.waker);

            polled_any = true;
            // 在任务原始所属 ScopeId 内轮询, 保证任务内嵌套 spawn_local/use_context 继承原作用域.
            let poll_res = slot.owner_scope.run(|| slot.future.as_mut().poll(&mut cx));
            match poll_res {
                Poll::Ready(()) => {
                    slot.finished.store(true, Ordering::Release);
                    slot.alive.store(false, Ordering::Release);
                    self.untrack_scope_task(slot.owner_scope, id);
                    drop(slot);
                }
                Poll::Pending => {
                    if slot.alive.load(Ordering::Acquire) {
                        self.tasks.borrow_mut().insert(id, slot);
                    } else {
                        self.untrack_scope_task(slot.owner_scope, id);
                        drop(slot);
                    }
                }
            }
        }

        polled_any
    }

    pub(crate) fn active_count(&self) -> usize {
        self.tasks.borrow().len()
    }
}
