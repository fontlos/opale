//! Imperative async mutation primitive ([`Action<I, O>`] and [`create_action`]) with
//! fine-grained separated `pending` / `value` signals.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use opale_reactive::{ReadSignal, current_scope};

use crate::runner::LatestTaskRunner;
use crate::runtime::{AsyncRuntime, current_async_runtime};

type ActionHandler<I, O> = Rc<dyn Fn(I) -> Pin<Box<dyn Future<Output = O>>>>;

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
    runner: LatestTaskRunner<O>,
}

impl<I: 'static, O: 'static> Clone for Action<I, O> {
    fn clone(&self) -> Self {
        Self {
            handler: Rc::clone(&self.handler),
            async_rt: self.async_rt.clone(),
            runner: self.runner.clone(),
        }
    }
}

impl<I: 'static, O: 'static> fmt::Debug for Action<I, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.runner.fmt_debug("Action", f)
    }
}

impl<I: 'static, O: 'static> Action<I, O> {
    pub(crate) fn new<Fut>(async_rt: AsyncRuntime, handler: impl Fn(I) -> Fut + 'static) -> Self
    where
        Fut: Future<Output = O> + 'static,
    {
        let runner = LatestTaskRunner::new(current_scope());
        let boxed: ActionHandler<I, O> = Rc::new(move |input| Box::pin(handler(input)));

        Self {
            handler: boxed,
            async_rt,
            runner,
        }
    }

    /// Trigger this action with `input`.
    ///
    /// Cancels any previous in-flight run (latest-wins). Safe no-op if the owning
    /// [`ScopeId`](opale_reactive::ScopeId) has been disposed.
    pub fn dispatch(&self, input: I) {
        let handler = Rc::clone(&self.handler);
        self.runner.launch(&self.async_rt, move || handler(input));
    }

    /// Read-only handle indicating whether an invocation is currently in flight.
    pub fn pending(&self) -> ReadSignal<bool> {
        self.runner.busy()
    }

    /// Tracked read of whether an invocation is currently in flight.
    pub fn is_pending(&self) -> bool {
        self.runner.is_busy()
    }

    /// Read-only handle to the latest completed output (`None` before first completion or after [`clear`](Self::clear)).
    pub fn value(&self) -> ReadSignal<Option<O>> {
        self.runner.value()
    }

    /// Tracked clone of the latest output, if present.
    pub fn get(&self) -> Option<O>
    where
        O: Clone,
    {
        self.runner.get()
    }

    /// Tracked borrow of the latest output without cloning.
    pub fn with<R>(&self, f: impl FnOnce(Option<&O>) -> R) -> R {
        self.runner.with(f)
    }

    /// Cancel any in-flight invocation and clear [`pending`](Self::pending) back to `false`.
    pub fn cancel(&self) {
        self.runner.cancel();
    }

    /// Clear the latest recorded output to `None`.
    pub fn clear(&self) {
        self.runner.clear();
    }
}

/// Create an imperative async [`Action<I, O>`] bound to `current_scope()`.
///
/// The action does not execute on mount; call [`Action::dispatch`] to invoke `handler`.
/// Any in-flight task is automatically cancelled when the owning [`ScopeId`](opale_reactive::ScopeId)
/// is disposed.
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
