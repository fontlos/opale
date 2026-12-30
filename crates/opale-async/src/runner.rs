//! Shared latest-wins async task runner backing both [`Resource`](crate::Resource)
//! and [`Action`](crate::Action).

use std::cell::RefCell;
use std::fmt;
use std::future::Future;
use std::rc::Rc;

use opale_reactive::{ReadSignal, ScopeId, Signal, batch, untracked};

use crate::executor::TaskHandle;
use crate::runtime::AsyncRuntime;

struct RunnerState {
    generation: u64,
    active_task: Option<TaskHandle>,
    disposed: bool,
}

impl RunnerState {
    const fn new() -> Self {
        Self {
            generation: 0,
            active_task: None,
            disposed: false,
        }
    }
}

pub(crate) struct LatestTaskRunner<T: 'static> {
    owner_scope: ScopeId,
    value: Signal<Option<T>>,
    busy: Signal<bool>,
    state: Rc<RefCell<RunnerState>>,
}

impl<T: 'static> Clone for LatestTaskRunner<T> {
    fn clone(&self) -> Self {
        Self {
            owner_scope: self.owner_scope,
            value: self.value,
            busy: self.busy,
            state: Rc::clone(&self.state),
        }
    }
}

impl<T: 'static> LatestTaskRunner<T> {
    pub(crate) fn new(owner_scope: ScopeId) -> Self {
        let value = owner_scope.create_signal(None::<T>);
        let busy = owner_scope.create_signal(false);
        let state = Rc::new(RefCell::new(RunnerState::new()));

        let cleanup_state = Rc::clone(&state);
        owner_scope.on_cleanup(move || {
            let task = {
                let mut st = cleanup_state.borrow_mut();
                st.disposed = true;
                st.generation = st.generation.wrapping_add(1);
                st.active_task.take()
            };
            if let Some(task) = task {
                task.cancel();
            }
        });

        Self {
            owner_scope,
            value,
            busy,
            state,
        }
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.owner_scope.is_alive() && !self.state.borrow().disposed
    }

    pub(crate) fn value(&self) -> ReadSignal<Option<T>> {
        self.value.read_only()
    }

    pub(crate) fn busy(&self) -> ReadSignal<bool> {
        self.busy.read_only()
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.busy.get()
    }

    pub(crate) fn get(&self) -> Option<T>
    where
        T: Clone,
    {
        self.value.get()
    }

    pub(crate) fn with<R>(&self, f: impl FnOnce(Option<&T>) -> R) -> R {
        self.value.with(|opt| f(opt.as_ref()))
    }

    /// Launch a new latest-wins future, cancelling any previous in-flight run.
    pub(crate) fn launch<Fut>(&self, async_rt: &AsyncRuntime, build_future: impl FnOnce() -> Fut)
    where
        Fut: Future<Output = T> + 'static,
    {
        if !self.is_alive() {
            return;
        }

        // 取消上一轮未完成请求并递增序号, 防止乱序旧结果覆盖新状态.
        let (my_gen, prev_task) = {
            let mut st = self.state.borrow_mut();
            st.generation = st.generation.wrapping_add(1);
            (st.generation, st.active_task.take())
        };
        if let Some(prev) = prev_task {
            prev.cancel();
        }

        // 在所属作用域内构造 Future 且不追踪外层依赖, 避免意外捕获非预期依赖.
        let fut = self.owner_scope.run(|| untracked(build_future));

        // 若 Future 同步构造期间触发了 cancel/re-dispatch/dispose, 直接放弃启动.
        {
            let st = self.state.borrow();
            if st.disposed || st.generation != my_gen || !self.owner_scope.is_alive() {
                return;
            }
        }

        let task_state = Rc::clone(&self.state);
        let owner_scope = self.owner_scope;
        let value = self.value;
        let busy = self.busy;

        // 先 spawn 并登记 active_task, 再通知 busy = true,
        // 避免监听 busy 的同步 Effect 重入 cancel/dispatch 时被后置覆盖或泄漏任务.
        let handle = async_rt.spawn_in_scope(owner_scope, async move {
            let output = fut.await;
            let is_current = {
                let mut st = task_state.borrow_mut();
                if st.disposed || st.generation != my_gen {
                    false
                } else {
                    st.active_task = None;
                    true
                }
            };
            if is_current && owner_scope.is_alive() {
                batch(|| {
                    let mut val = value;
                    let mut busy_sig = busy;
                    val.try_set(Some(output));
                    if busy_sig.try_get() == Some(true) {
                        busy_sig.try_set(false);
                    }
                });
            }
        });
        self.state.borrow_mut().active_task = Some(handle);

        if self.busy.try_get() == Some(false) {
            let mut busy_sig = self.busy;
            busy_sig.try_set(true);
        }
    }

    pub(crate) fn cancel(&self) {
        let task = {
            let mut st = self.state.borrow_mut();
            st.generation = st.generation.wrapping_add(1);
            st.active_task.take()
        };
        if let Some(task) = task {
            task.cancel();
        }
        if self.owner_scope.is_alive() && self.busy.try_get() == Some(true) {
            let mut busy_sig = self.busy;
            busy_sig.try_set(false);
        }
    }

    pub(crate) fn clear(&self) {
        if !self.owner_scope.is_alive() {
            return;
        }
        if self.value.try_with(Option::is_some) == Some(true) {
            let mut val = self.value;
            val.try_set(None);
        }
    }

    pub(crate) fn fmt_debug(&self, name: &str, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct(name);
        if let Ok(st) = self.state.try_borrow() {
            s.field("generation", &st.generation)
                .field("in_flight", &st.active_task.is_some())
                .field("disposed", &st.disposed);
        }
        s.finish()
    }
}
