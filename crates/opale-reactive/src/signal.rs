//! Fine-grained reactive `Signal<T>` handle backed by generational arena storage.

use std::any::Any;
use std::cell::RefCell;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::arena::SlotKey;
use crate::graph::SourceKey;
use crate::runtime::{RuntimeId, try_with_active_runtime, with_active_runtime};

/// A lightweight `Copy` handle to a reactive value owned by a [`ScopeId`](crate::ScopeId).
///
/// `Signal<T>` is `Copy` regardless of whether `T` is `Copy`, and is strictly
/// `!Send` and `!Sync`.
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
pub struct Signal<T> {
    runtime_id: RuntimeId,
    key: SlotKey,
    _marker: PhantomData<fn() -> T>,
    _not_send_sync: PhantomData<*const ()>,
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
            _marker: PhantomData,
            _not_send_sync: PhantomData,
        }
    }

    #[cfg(test)]
    pub(crate) const fn key(self) -> SlotKey {
        self.key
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
    pub fn set(self, value: T) {
        self.update(|slot| *slot = value);
    }

    /// Replace the signal's value only if `value != current`, returning whether it changed.
    pub fn set_if_changed(self, value: T) -> bool
    where
        T: PartialEq,
    {
        let cell = self.clone_cell_and_track(false);
        let changed = {
            let mut borrowed = cell.try_borrow_mut().unwrap_or_else(|_| {
                panic!("cannot write to a Signal while it is already borrowed");
            });
            let Some(slot) = borrowed.downcast_mut::<T>() else {
                unreachable!("signal slot type must match Signal<T>");
            };
            if *slot == value {
                false
            } else {
                *slot = value;
                true
            }
        };

        if changed {
            self.notify_changed();
        }
        changed
    }

    /// Mutate the signal's value in place and notify dependents.
    pub fn update(self, f: impl FnOnce(&mut T)) {
        let cell = self.clone_cell_and_track(false);
        {
            let mut borrowed = cell.try_borrow_mut().unwrap_or_else(|_| {
                panic!("cannot write to a Signal while it is already borrowed");
            });
            let Some(slot) = borrowed.downcast_mut::<T>() else {
                unreachable!("signal slot type must match Signal<T>");
            };
            f(slot);
        }
        self.notify_changed();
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

    /// Whether this signal is still alive in the active runtime.
    pub fn is_alive(self) -> bool {
        try_with_active_runtime(self.runtime_id, |rt| {
            Some(rt.signals.borrow().contains(self.key))
        })
        .unwrap_or(false)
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

    fn notify_changed(self) {
        with_active_runtime(self.runtime_id, |rt| {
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
        });
    }
}
