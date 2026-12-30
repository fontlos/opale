//! Lazy, glitch-free, equality-short-circuiting derived [`Memo<T>`] handle.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::rc::Rc;

use crate::ReadSignal;
use crate::arena::SlotKey;
use crate::graph::SourceKey;
use crate::runtime::{RuntimeId, try_with_active_runtime, with_active_runtime};

/// A lightweight `Copy` handle to a lazily cached derived computation.
///
/// `Memo<T>` only recomputes when read and at least one upstream dependency
/// actually changed. If the recomputed value equals the previous cached value
/// (`PartialEq`), downstream memos and effects skip re-running.
///
/// ```compile_fail
/// use opale_reactive::Memo;
/// fn assert_send<T: Send>() {}
/// assert_send::<Memo<i32>>();
/// ```
///
/// ```compile_fail
/// use opale_reactive::Memo;
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<Memo<i32>>();
/// ```
pub struct Memo<T> {
    runtime_id: RuntimeId,
    key: SlotKey,
    marker: PhantomData<*const T>,
}

impl<T> Copy for Memo<T> {}

impl<T> Clone for Memo<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PartialEq for Memo<T> {
    fn eq(&self, other: &Self) -> bool {
        self.runtime_id == other.runtime_id && self.key == other.key
    }
}

impl<T> Eq for Memo<T> {}

impl<T> Hash for Memo<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.runtime_id.hash(state);
        self.key.hash(state);
    }
}

impl<T> fmt::Debug for Memo<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Memo")
            .field("runtime_id", &self.runtime_id)
            .field("key", &self.key)
            .finish()
    }
}

impl<T: 'static> Memo<T> {
    pub(crate) const fn new(runtime_id: RuntimeId, key: SlotKey) -> Self {
        Self {
            runtime_id,
            key,
            marker: PhantomData,
        }
    }

    /// Convert this memo into a type-level read-only [`ReadSignal<T>`].
    pub fn read_only(self) -> ReadSignal<T> {
        ReadSignal::from(self)
    }

    /// Read a clone of the derived value, refreshing if stale and subscribing the active observer.
    pub fn get(self) -> T
    where
        T: Clone,
    {
        self.with(Clone::clone)
    }

    /// Read a clone of the derived value without subscribing the active observer.
    pub fn get_untracked(self) -> T
    where
        T: Clone,
    {
        self.with_untracked(Clone::clone)
    }

    /// Read a clone of the derived value if this memo is alive in the active runtime.
    pub fn try_get(self) -> Option<T>
    where
        T: Clone,
    {
        self.try_with(Clone::clone)
    }

    /// Borrow the cached derived value inside `f`, refreshing if stale and subscribing.
    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        let compute = self.resolve_compute(true);
        let borrowed = compute.borrow();
        let Some(value) = borrowed.value_any().and_then(|v| v.downcast_ref::<T>()) else {
            unreachable!("memo slot value must be populated and match Memo<T>");
        };
        f(value)
    }

    /// Borrow the cached derived value inside `f` without subscribing the active observer.
    pub fn with_untracked<R>(self, f: impl FnOnce(&T) -> R) -> R {
        let compute = self.resolve_compute(false);
        let borrowed = compute.borrow();
        let Some(value) = borrowed.value_any().and_then(|v| v.downcast_ref::<T>()) else {
            unreachable!("memo slot value must be populated and match Memo<T>");
        };
        f(value)
    }

    /// Borrow the cached derived value if alive in the active runtime, without subscribing.
    pub fn try_with<R>(self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let compute = try_with_active_runtime(self.runtime_id, |rt| {
            if !rt.graph.borrow().memos.contains(self.key) {
                return None;
            }
            let _ = rt.ensure_memo_fresh(self.key);
            rt.graph
                .borrow()
                .memos
                .get(self.key)
                .map(|node| Rc::clone(&node.compute))
        })?;
        let borrowed = compute.try_borrow().ok()?;
        let value = borrowed.value_any()?.downcast_ref::<T>()?;
        Some(f(value))
    }

    fn resolve_compute(self, track: bool) -> Rc<std::cell::RefCell<dyn crate::graph::MemoCompute>> {
        with_active_runtime(self.runtime_id, |rt| {
            let version = rt.ensure_memo_fresh(self.key);
            if track {
                rt.track_source(SourceKey::Memo(self.key), version);
            }
            let graph = rt.graph.borrow();
            let Some(node) = graph.memos.get(self.key) else {
                panic!("cannot access a disposed Memo");
            };
            Rc::clone(&node.compute)
        })
    }

    /// Whether this memo is still alive in the active runtime.
    pub fn is_alive(self) -> bool {
        try_with_active_runtime(self.runtime_id, |rt| {
            Some(rt.graph.borrow().memos.contains(self.key))
        })
        .unwrap_or(false)
    }
}

impl<T: fmt::Display + 'static> fmt::Display for Memo<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.with(|value| fmt::Display::fmt(value, f))
    }
}
