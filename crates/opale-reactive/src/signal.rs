//! Fine-grained reactive `Signal<T>` handle backed by generational arena storage.

use std::any::Any;
use std::cell::RefCell;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::ops::{
    AddAssign, BitAndAssign, BitOrAssign, BitXorAssign, DivAssign, MulAssign, RemAssign, ShlAssign,
    ShrAssign, SubAssign,
};
use std::rc::Rc;

use crate::ReadSignal;
use crate::arena::SlotKey;
use crate::future::SignalChanged;
use crate::graph::SourceKey;
use crate::runtime::{
    RuntimeId, try_with_active_runtime, try_with_active_runtime_rc, with_active_runtime,
};

/// A lightweight `Copy` handle to a writable reactive value owned by a [`ScopeId`](crate::ScopeId).
///
/// `Signal<T>` is `Copy` regardless of whether `T` is `Copy`, and is strictly
/// `!Send` and `!Sync`. Mutating methods and compound assignment operators take
/// `&mut self` so local mutation intent is explicit and accidental writes inside
/// read-only `Fn()` closures (such as memos and paint bindings) are rejected at
/// compile time. Convert to [`ReadSignal<T>`] via [`read_only`](Signal::read_only)
/// for type-level read-only boundaries across components.
///
/// ```compile_fail
/// use opale_reactive::Signal;
/// fn assert_send<T: Send>() {}
/// assert_send::<Signal<i32>>();
/// ```
///
/// ```compile_fail
/// use opale_reactive::Signal;
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<Signal<i32>>();
/// ```
///
/// ```compile_fail
/// use opale_reactive::{ReactiveRuntime, create_signal};
/// let rt = ReactiveRuntime::new();
/// rt.enter(|| {
///     let count = create_signal(0_i32);
///     count += 1;
/// });
/// ```
pub struct Signal<T> {
    runtime_id: RuntimeId,
    key: SlotKey,
    marker: PhantomData<*const T>,
}

impl<T> Copy for Signal<T> {}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PartialEq for Signal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.runtime_id == other.runtime_id && self.key == other.key
    }
}

impl<T> Eq for Signal<T> {}

impl<T> Hash for Signal<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.runtime_id.hash(state);
        self.key.hash(state);
    }
}

impl<T> fmt::Debug for Signal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Signal")
            .field("runtime_id", &self.runtime_id)
            .field("key", &self.key)
            .finish()
    }
}

impl<T: 'static> Signal<T> {
    pub(crate) const fn new(runtime_id: RuntimeId, key: SlotKey) -> Self {
        Self {
            runtime_id,
            key,
            marker: PhantomData,
        }
    }

    #[cfg(test)]
    pub(crate) const fn key(self) -> SlotKey {
        self.key
    }

    /// Convert this writable signal into a type-level read-only [`ReadSignal<T>`].
    pub fn read_only(self) -> ReadSignal<T> {
        ReadSignal::from(self)
    }

    /// Read a clone of the signal's value, subscribing the active observer if any.
    pub fn get(self) -> T
    where
        T: Clone,
    {
        self.with(Clone::clone)
    }

    /// Read a clone of the signal's value without subscribing to changes.
    pub fn get_untracked(self) -> T
    where
        T: Clone,
    {
        self.with_untracked(Clone::clone)
    }

    /// Read a clone of the value if the signal's scope is still alive and its runtime is active.
    pub fn try_get(self) -> Option<T>
    where
        T: Clone,
    {
        self.try_with(Clone::clone)
    }

    /// Borrow the signal's value inside `f`, subscribing the active observer if any.
    ///
    /// Reading or writing *other* signals inside `f` is always safe because
    /// the outer arena borrow is released before `f` runs.
    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        let cell = self.clone_cell_and_track(true);
        let borrowed = cell.borrow();
        let Some(value) = borrowed.downcast_ref::<T>() else {
            unreachable!("signal slot type must match Signal<T>");
        };
        f(value)
    }

    /// Borrow the signal's value inside `f` without subscribing to changes.
    pub fn with_untracked<R>(self, f: impl FnOnce(&T) -> R) -> R {
        let cell = self.clone_cell_and_track(false);
        let borrowed = cell.borrow();
        let Some(value) = borrowed.downcast_ref::<T>() else {
            unreachable!("signal slot type must match Signal<T>");
        };
        f(value)
    }

    /// Borrow the signal's value if alive and its runtime is active, without subscribing.
    pub fn try_with<R>(self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let cell = try_with_active_runtime(self.runtime_id, |rt| {
            rt.signals
                .borrow()
                .get(self.key)
                .map(|slot| Rc::clone(&slot.value))
        })?;
        let borrowed = cell.try_borrow().ok()?;
        let value = borrowed.downcast_ref::<T>()?;
        Some(f(value))
    }

    /// Replace the signal's value and notify dependents unconditionally.
    pub fn set(&mut self, value: T) {
        self.update(|slot| *slot = value);
    }

    /// Replace the signal's value only if `value != current`, returning whether it changed.
    pub fn set_if_changed(&mut self, value: T) -> bool
    where
        T: PartialEq,
    {
        self.try_update_inner(|slot| {
            if *slot == value {
                (false, false)
            } else {
                *slot = value;
                (true, true)
            }
        })
    }

    /// Mutate the signal's value in place, return `f`'s result, and notify dependents.
    pub fn update<R>(&mut self, f: impl FnOnce(&mut T) -> R) -> R {
        self.try_update_inner(|slot| (true, f(slot)))
    }

    /// Replace the signal's value if alive and its runtime is active, returning `true` on success.
    ///
    /// Unlike [`set`](Signal::set), this never panics if the owning scope was already disposed.
    pub fn try_set(&mut self, value: T) -> bool {
        self.try_update(|slot| *slot = value).is_some()
    }

    /// Mutate the signal's value in place if alive, its runtime is active, and not currently borrowed.
    ///
    /// Returns `None` without panicking if the signal was disposed or cannot be mutably borrowed.
    pub fn try_update<R>(&mut self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        try_with_active_runtime(self.runtime_id, |rt| {
            let cell = rt
                .signals
                .borrow()
                .get(self.key)
                .map(|slot| Rc::clone(&slot.value))?;
            let output = {
                let mut borrowed = cell.try_borrow_mut().ok()?;
                let slot = borrowed.downcast_mut::<T>()?;
                f(slot)
            };
            self.notify_changed_in(rt);
            Some(output)
        })
    }

    /// Return the monotonic write version of this signal.
    pub fn version(self) -> u64 {
        with_active_runtime(self.runtime_id, |rt| {
            let signals = rt.signals.borrow();
            let Some(slot) = signals.get(self.key) else {
                panic!("cannot read version of a disposed Signal");
            };
            slot.version
        })
    }

    /// Return the monotonic write version if alive and its runtime is active.
    pub fn try_version(self) -> Option<u64> {
        try_with_active_runtime(self.runtime_id, |rt| {
            rt.signals.borrow().get(self.key).map(|slot| slot.version)
        })
    }

    /// Create a `!Send` future that resolves to `true` on the next write to this
    /// signal, or `false` if the signal (or its runtime) is disposed.
    ///
    /// Dropping the returned [`SignalChanged`] automatically unregisters its waker.
    pub fn changed(self) -> SignalChanged {
        try_with_active_runtime_rc(self.runtime_id, |rt| {
            let version = rt.signals.borrow().get(self.key)?.version;
            Some(SignalChanged::new(Rc::downgrade(rt), self.key, version))
        })
        .unwrap_or_else(|| SignalChanged::disposed(self.key))
    }

    /// Whether this signal is still alive in the active runtime.
    pub fn is_alive(self) -> bool {
        try_with_active_runtime(self.runtime_id, |rt| {
            Some(rt.signals.borrow().contains(self.key))
        })
        .unwrap_or(false)
    }

    fn try_update_inner<R>(&mut self, f: impl FnOnce(&mut T) -> (bool, R)) -> R {
        with_active_runtime(self.runtime_id, |rt| {
            let cell = {
                let signals = rt.signals.borrow();
                let Some(slot) = signals.get(self.key) else {
                    panic!("cannot access a disposed Signal");
                };
                Rc::clone(&slot.value)
            };
            let (changed, output) = {
                let mut borrowed = cell.try_borrow_mut().unwrap_or_else(|_| {
                    panic!("cannot write to a Signal while it is already borrowed");
                });
                let Some(slot) = borrowed.downcast_mut::<T>() else {
                    unreachable!("signal slot type must match Signal<T>");
                };
                f(slot)
            };
            if changed {
                self.notify_changed_in(rt);
            }
            output
        })
    }

    fn clone_cell_and_track(self, track: bool) -> Rc<RefCell<dyn Any>> {
        // 瞬时借用外层 arena 并克隆出该槽位的 Rc, 随后立刻释放外层借用,
        // 保证用户闭包内部嵌套读写其他任意信号绝不触发外层 RefCell 冲突.
        with_active_runtime(self.runtime_id, |rt| {
            let (cell, version) = {
                let signals = rt.signals.borrow();
                let Some(slot) = signals.get(self.key) else {
                    panic!("cannot access a disposed Signal");
                };
                (Rc::clone(&slot.value), slot.version)
            };
            if track {
                rt.track_source(SourceKey::Signal(self.key), version);
            }
            cell
        })
    }

    fn notify_changed_in(self, rt: &crate::runtime::RuntimeInner) {
        {
            let mut signals = rt.signals.borrow_mut();
            if let Some(slot) = signals.get_mut(self.key) {
                slot.version = slot.version.wrapping_add(1);
            } else {
                return;
            }
        }
        rt.graph
            .borrow_mut()
            .propagate_dirty(SourceKey::Signal(self.key));
        rt.maybe_flush();
        rt.wakers.wake(self.key);
    }
}

impl<T: fmt::Display + 'static> fmt::Display for Signal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.with(|value| fmt::Display::fmt(value, f))
    }
}

macro_rules! impl_compound_assign {
    ($trait_name:ident, $method:ident) => {
        impl<T, Rhs> $trait_name<Rhs> for Signal<T>
        where
            T: $trait_name<Rhs> + 'static,
        {
            fn $method(&mut self, rhs: Rhs) {
                self.update(|slot| $trait_name::$method(slot, rhs));
            }
        }
    };
}

impl_compound_assign!(AddAssign, add_assign);
impl_compound_assign!(SubAssign, sub_assign);
impl_compound_assign!(MulAssign, mul_assign);
impl_compound_assign!(DivAssign, div_assign);
impl_compound_assign!(RemAssign, rem_assign);
impl_compound_assign!(BitAndAssign, bitand_assign);
impl_compound_assign!(BitOrAssign, bitor_assign);
impl_compound_assign!(BitXorAssign, bitxor_assign);
impl_compound_assign!(ShlAssign, shl_assign);
impl_compound_assign!(ShrAssign, shr_assign);

impl Signal<bool> {
    /// Invert the boolean value in place and notify dependents.
    pub fn toggle(&mut self) {
        self.update(|v| *v = !*v);
    }
}

impl<T: 'static> Signal<Vec<T>> {
    /// Append an element to the vector and notify dependents.
    pub fn push(&mut self, value: T) {
        self.update(|vec| vec.push(value));
    }

    /// Pop the last element, notifying dependents only if the vector was non-empty.
    pub fn pop(&mut self) -> Option<T> {
        self.try_update_inner(|vec| {
            let popped = vec.pop();
            (popped.is_some(), popped)
        })
    }

    /// Clear all elements, notifying dependents only if the vector was non-empty.
    pub fn clear(&mut self) {
        self.try_update_inner(|vec| {
            if vec.is_empty() {
                (false, ())
            } else {
                vec.clear();
                (true, ())
            }
        });
    }

    /// Retain only elements satisfying `f`, notifying dependents only if the length changed.
    pub fn retain(&mut self, f: impl FnMut(&T) -> bool) {
        self.try_update_inner(|vec| {
            let before = vec.len();
            vec.retain(f);
            (vec.len() != before, ())
        });
    }

    /// Return the vector length while subscribing the active observer if any.
    pub fn len(self) -> usize {
        self.with(Vec::len)
    }

    /// Return whether the vector is empty while subscribing the active observer if any.
    pub fn is_empty(self) -> bool {
        self.with(Vec::is_empty)
    }
}

impl<T: 'static> Signal<Option<T>> {
    /// Take the contained value leaving `None`, notifying dependents only if it was `Some`.
    pub fn take(&mut self) -> Option<T> {
        self.try_update_inner(|opt| {
            let taken = opt.take();
            (taken.is_some(), taken)
        })
    }

    /// Return whether the option is `Some` while subscribing the active observer if any.
    pub fn is_some(self) -> bool {
        self.with(Option::is_some)
    }

    /// Return whether the option is `None` while subscribing the active observer if any.
    pub fn is_none(self) -> bool {
        self.with(Option::is_none)
    }
}

impl Signal<String> {
    /// Append a string slice and notify dependents if `s` is non-empty.
    pub fn push_str(&mut self, s: &str) {
        self.try_update_inner(|text| {
            if s.is_empty() {
                (false, ())
            } else {
                text.push_str(s);
                (true, ())
            }
        });
    }

    /// Clear the string, notifying dependents only if it was non-empty.
    pub fn clear(&mut self) {
        self.try_update_inner(|text| {
            if text.is_empty() {
                (false, ())
            } else {
                text.clear();
                (true, ())
            }
        });
    }

    /// Return the byte length of the string while subscribing the active observer if any.
    pub fn len(self) -> usize {
        self.with(String::len)
    }

    /// Return whether the string is empty while subscribing the active observer if any.
    pub fn is_empty(self) -> bool {
        self.with(String::is_empty)
    }
}
