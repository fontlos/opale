//! Imperative async mutation primitive ([`Action<I, O>`] and [`create_action`]) with
//! fine-grained separated `pending` / `value` signals.

use std::cell::RefCell;
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::rc::Rc;

use opale_reactive::{ReadSignal, ScopeId, Signal, batch, current_scope, untracked};

use crate::executor::TaskHandle;
use crate::runtime::{AsyncRuntime, current_async_runtime};

type ActionHandler<I, O> = Rc<dyn Fn(I) -> Pin<Box<dyn Future<Output = O>>>>;

struct ActionState {
    generation: u64,
    active_task: Option<TaskHandle>,
    disposed: bool,
}

impl ActionState {
    const fn new() -> Self {
        Self {
            generation: 0,
            active_task: None,
            disposed: false,
        }
    }
}

/// An imperative async command with fine-grained separated [`pending`](Self::pending)
/// and [`value`](Self::value) signals.
///
/// Unlike [`Resource`](crate::Resource), an `Action<I, O>` does **not** run on mount;
/// it runs only when [`dispatch`](Self::dispatch) is called (for example from a button
/// click or form submission). Calling `dispatch` while a previous run is still pending
/// cancels the previous task (latest-wins) and guards against out-of-order completion.
///
/// ```compile_fail
/// use opale_async::Action;
/// fn assert_send<T: Send>() {}
/// assert_send::<Action<String, usize>>();
/// ```
pub struct Action<I: 'static, O: 'static> {
    handler: ActionHandler<I, O>,
    async_rt: AsyncRuntime,
    pending: Signal<bool>,
    value: Signal<Option<O>>,
    state: Rc<RefCell<ActionState>>,
    owner_scope: ScopeId,
    _not_send_sync: PhantomData<*const ()>,
}

impl<I: 'static, O: 'static> Clone for Action<I, O> {
    fn clone(&self) -> Self {
        Self {
            handler: Rc::clone(&self.handler),
            async_rt: self.async_rt.clone(),
            pending: self.pending,
            value: self.value,
            state: Rc::clone(&self.state),
            owner_scope: self.owner_scope,
            _not_send_sync: PhantomData,
        }
    }
}

impl<I: 'static, O: 'static> fmt::Debug for Action<I, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let st = self.state.borrow();
        f.debug_struct("Action")
            .field("generation", &st.generation)
            .field("in_flight", &st.active_task.is_some())
            .field("disposed", &st.disposed)
            .finish()
    }
}

impl<I: 'static, O: 'static> Action<I, O> {
    pub(crate) fn new<Fut>(async_rt: AsyncRuntime, handler: impl Fn(I) -> Fut + 'static) -> Self
    where
        Fut: Future<Output = O> + 'static,
    {
        let owner_scope = current_scope();
        let pending = owner_scope.create_signal(false);
        let value = owner_scope.create_signal(None::<O>);
        let state = Rc::new(RefCell::new(ActionState::new()));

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

        let boxed: ActionHandler<I, O> = Rc::new(move |input| Box::pin(handler(input)));

        Self {
            handler: boxed,
            async_rt,
            pending,
            value,
            state,
            owner_scope,
            _not_send_sync: PhantomData,
        }
    }

    /// Trigger this action with `input`.
    ///
    /// Cancels any previous in-flight run (latest-wins). Safe no-op if the owning
    /// [`ScopeId`] has been disposed.
    pub fn dispatch(&self, input: I) {
        if self.state.borrow().disposed || !self.owner_scope.is_alive() {
            return;
        }

        let (my_gen, prev_task) = {
            let mut st = self.state.borrow_mut();
            st.generation = st.generation.wrapping_add(1);
            (st.generation, st.active_task.take())
        };
        if let Some(prev) = prev_task {
            prev.cancel();
        }

        // 在所属作用域内构造 Future 且不追踪外层依赖, 兼容从 on_click 等根作用域回调触发.
        let fut = self.owner_scope.run(|| untracked(|| (self.handler)(input)));

        {
            let st = self.state.borrow();
            if st.disposed || st.generation != my_gen || !self.owner_scope.is_alive() {
                return;
            }
        }

        untracked(|| {
            if !self.pending.get_untracked() {
                let mut pend = self.pending;
                pend.try_set(true);
            }
        });

        let task_state = Rc::clone(&self.state);
        let owner_scope = self.owner_scope;
        let value = self.value;
        let pending = self.pending;

        let handle = self
            .async_rt
            .spawn_in_scope(owner_scope, false, async move {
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
                        let mut pend = pending;
                        val.try_set(Some(output));
                        if pend.get_untracked() {
                            pend.try_set(false);
                        }
                    });
                }
            });

        self.state.borrow_mut().active_task = Some(handle);
    }

    /// Read-only handle indicating whether an invocation is currently in flight.
    pub fn pending(&self) -> ReadSignal<bool> {
        self.pending.read_only()
    }

    /// Tracked read of whether an invocation is currently in flight.
    pub fn is_pending(&self) -> bool {
        self.pending.get()
    }

    /// Read-only handle to the latest completed output (`None` before first completion or after [`clear`](Self::clear)).
    pub fn value(&self) -> ReadSignal<Option<O>> {
        self.value.read_only()
    }

    /// Tracked clone of the latest output, if present.
    pub fn get(&self) -> Option<O>
    where
        O: Clone,
    {
        self.value.get()
    }

    /// Tracked borrow of the latest output without cloning.
    pub fn with<R>(&self, f: impl FnOnce(Option<&O>) -> R) -> R {
        self.value.with(|opt| f(opt.as_ref()))
    }

    /// Cancel any in-flight invocation and clear [`pending`](Self::pending) back to `false`.
    pub fn cancel(&self) {
        let task = {
            let mut st = self.state.borrow_mut();
            st.generation = st.generation.wrapping_add(1);
            st.active_task.take()
        };
        if let Some(task) = task {
            task.cancel();
        }
        if self.owner_scope.is_alive() && self.pending.get_untracked() {
            let mut pend = self.pending;
            pend.try_set(false);
        }
    }

    /// Clear the latest recorded output to `None`.
    pub fn clear(&self) {
        if !self.owner_scope.is_alive() {
            return;
        }
        if self.value.with_untracked(Option::is_some) {
            let mut val = self.value;
            val.try_set(None);
        }
    }
}

/// Create an imperative async [`Action<I, O>`] bound to `current_scope()`.
///
/// The action does not execute on mount; call [`Action::dispatch`] to invoke `handler`.
/// Any in-flight task is automatically cancelled when the owning [`ScopeId`] is disposed.
///
/// Requires an [`AsyncRuntime`] provided on the current reactive scope chain.
pub fn create_action<I, O, Fut>(handler: impl Fn(I) -> Fut + 'static) -> Action<I, O>
where
    I: 'static,
    O: 'static,
    Fut: Future<Output = O> + 'static,
{
    current_async_runtime().create_action(handler)
}
