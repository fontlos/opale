//! Reactive async query primitive ([`Resource<T>`] and [`create_resource`]) with
//! fine-grained separated `value` / `loading` signals and stale-while-revalidate refresh.

use std::cell::RefCell;
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;

use opale_reactive::{ReadSignal, ScopeId, Signal, batch, current_scope, untracked};

use crate::executor::TaskHandle;
use crate::runtime::{AsyncRuntime, current_async_runtime};

struct ResourceState {
    generation: u64,
    active_task: Option<TaskHandle>,
    disposed: bool,
}

impl ResourceState {
    const fn new() -> Self {
        Self {
            generation: 0,
            active_task: None,
            disposed: false,
        }
    }
}

/// A reactive async data loader with fine-grained separated [`value`](Self::value)
/// and [`loading`](Self::loading) signals.
///
/// Created via [`create_resource`], a `Resource<T>` automatically fetches on mount,
/// cancels stale requests when its reactive source changes, preserves the previous
/// value during [`reload`](Self::reload) (Stale-While-Revalidate), and cancels any
/// in-flight task when its owning [`ScopeId`] is disposed.
///
/// ```compile_fail
/// use opale_async::Resource;
/// fn assert_send<T: Send>() {}
/// assert_send::<Resource<String>>();
/// ```
pub struct Resource<T: 'static> {
    value: Signal<Option<T>>,
    loading: Signal<bool>,
    reload_tick: Signal<u64>,
    state: Rc<RefCell<ResourceState>>,
    owner_scope: ScopeId,
    _not_send_sync: PhantomData<*const ()>,
}

impl<T: 'static> Clone for Resource<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value,
            loading: self.loading,
            reload_tick: self.reload_tick,
            state: Rc::clone(&self.state),
            owner_scope: self.owner_scope,
            _not_send_sync: PhantomData,
        }
    }
}

impl<T: 'static> fmt::Debug for Resource<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let st = self.state.borrow();
        f.debug_struct("Resource")
            .field("generation", &st.generation)
            .field("in_flight", &st.active_task.is_some())
            .field("disposed", &st.disposed)
            .finish()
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
        let value = owner_scope.create_signal(None::<T>);
        let loading = owner_scope.create_signal(false);
        let reload_tick = owner_scope.create_signal(0_u64);
        let state = Rc::new(RefCell::new(ResourceState::new()));

        // 在所属作用域注册唯一一次清理钩子, 避免多次 reload 累积 on_cleanup 闭包.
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

        let effect_state = Rc::clone(&state);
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

            if effect_state.borrow().disposed || !owner_scope.is_alive() {
                return;
            }

            // 取消上一轮未完成请求并递增序号, 防止乱序旧结果覆盖新状态.
            let (my_gen, prev_task) = {
                let mut st = effect_state.borrow_mut();
                st.generation = st.generation.wrapping_add(1);
                (st.generation, st.active_task.take())
            };
            if let Some(prev) = prev_task {
                prev.cancel();
            }

            // fetcher 构造 Future 期间切回 owner_scope 并 untracked, 避免意外捕获非 source 依赖.
            let fut = owner_scope.run(|| untracked(|| fetcher(key)));

            // 若 fetcher 同步阶段期间触发了 cancel/reload/dispose, 直接放弃启动.
            {
                let st = effect_state.borrow();
                if st.disposed || st.generation != my_gen || !owner_scope.is_alive() {
                    return;
                }
            }

            untracked(|| {
                if !loading.get_untracked() {
                    let mut load = loading;
                    load.try_set(true);
                }
            });

            let task_state = Rc::clone(&effect_state);
            let handle = async_rt.spawn_in_scope(owner_scope, false, async move {
                let result = fut.await;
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
                        let mut load = loading;
                        val.try_set(Some(result));
                        if load.get_untracked() {
                            load.try_set(false);
                        }
                    });
                }
            });

            effect_state.borrow_mut().active_task = Some(handle);
        });

        Self {
            value,
            loading,
            reload_tick,
            state,
            owner_scope,
            _not_send_sync: PhantomData,
        }
    }

    /// Read-only handle to the loaded data (`None` until first completion or after [`clear`](Self::clear)).
    ///
    /// Subscribing to `value()` is isolated from [`loading`](Self::loading): calling
    /// [`reload`](Self::reload) does not notify `value()` subscribers until new data arrives.
    pub fn value(&self) -> ReadSignal<Option<T>> {
        self.value.read_only()
    }

    /// Read-only handle indicating whether a fetch is currently in flight.
    pub fn loading(&self) -> ReadSignal<bool> {
        self.loading.read_only()
    }

    /// Tracked read of whether a fetch is currently in flight.
    pub fn is_loading(&self) -> bool {
        self.loading.get()
    }

    /// Tracked clone of the current value, if loaded.
    pub fn get(&self) -> Option<T>
    where
        T: Clone,
    {
        self.value.get()
    }

    /// Tracked borrow of the current value without cloning.
    pub fn with<R>(&self, f: impl FnOnce(Option<&T>) -> R) -> R {
        self.value.with(|opt| f(opt.as_ref()))
    }

    /// Re-run the fetcher with the current source while preserving existing data (Stale-While-Revalidate).
    ///
    /// Cancels any previous in-flight fetch. Safe no-op if the owning scope has been disposed.
    pub fn reload(&self) {
        if !self.owner_scope.is_alive() || self.state.borrow().disposed {
            return;
        }
        let mut tick = self.reload_tick;
        tick.try_update(|n| *n = n.wrapping_add(1));
    }

    /// Clear the cached value to `None` without starting a new fetch.
    pub fn clear(&self) {
        if !self.owner_scope.is_alive() {
            return;
        }
        if self.value.with_untracked(Option::is_some) {
            let mut val = self.value;
            val.try_set(None);
        }
    }

    /// Clear the cached value to `None` and immediately start a fresh fetch in one reactive batch.
    pub fn reload_clear(&self) {
        if !self.owner_scope.is_alive() || self.state.borrow().disposed {
            return;
        }
        batch(|| {
            self.clear();
            self.reload();
        });
    }

    /// Cancel any in-flight fetch and set [`loading`](Self::loading) back to `false`.
    pub fn cancel(&self) {
        let task = {
            let mut st = self.state.borrow_mut();
            st.generation = st.generation.wrapping_add(1);
            st.active_task.take()
        };
        if let Some(task) = task {
            task.cancel();
        }
        if self.owner_scope.is_alive() && self.loading.get_untracked() {
            let mut load = self.loading;
            load.try_set(false);
        }
    }
}

/// Create a reactive async [`Resource<T>`] bound to `current_scope()`.
///
/// The resource immediately runs `fetcher(source())` on mount, automatically cancels
/// stale requests and refetches whenever `source()` changes to a new value, and cleans
/// up automatically when the owning [`ScopeId`] is disposed.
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
