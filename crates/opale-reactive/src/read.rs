//! Type-level read-only reactive [`ReadSignal<T>`] handle unifying [`Signal`] and [`Memo`].

use std::fmt;
use std::hash::{Hash, Hasher};

use crate::{Memo, Signal};

enum ReadBacking<T> {
    Signal(Signal<T>),
    Memo(Memo<T>),
}

impl<T> Copy for ReadBacking<T> {}

impl<T> Clone for ReadBacking<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PartialEq for ReadBacking<T> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Signal(a), Self::Signal(b)) => a == b,
            (Self::Memo(a), Self::Memo(b)) => a == b,
            _ => false,
        }
    }
}

impl<T> Eq for ReadBacking<T> {}

impl<T> Hash for ReadBacking<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Self::Signal(sig) => sig.hash(state),
            Self::Memo(memo) => memo.hash(state),
        }
    }
}

impl<T> fmt::Debug for ReadBacking<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Signal(sig) => f.debug_tuple("Signal").field(sig).finish(),
            Self::Memo(memo) => f.debug_tuple("Memo").field(memo).finish(),
        }
    }
}

/// A lightweight `Copy` read-only handle to a reactive value backed by either a
/// [`Signal<T>`] or a [`Memo<T>`].
///
/// Passing `ReadSignal<T>` across component boundaries statically prevents
/// downstream components from mutating upstream state, while accepting both
/// writable signals and derived memos seamlessly via [`From`] or `.read_only()`.
///
/// ```compile_fail
/// use opale_reactive::ReadSignal;
/// fn assert_send<T: Send>() {}
/// assert_send::<ReadSignal<i32>>();
/// ```
///
/// ```compile_fail
/// use opale_reactive::ReadSignal;
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<ReadSignal<i32>>();
/// ```
pub struct ReadSignal<T> {
    backing: ReadBacking<T>,
}

impl<T> Copy for ReadSignal<T> {}

impl<T> Clone for ReadSignal<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PartialEq for ReadSignal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.backing == other.backing
    }
}

impl<T> Eq for ReadSignal<T> {}

impl<T> Hash for ReadSignal<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.backing.hash(state);
    }
}

impl<T> fmt::Debug for ReadSignal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadSignal")
            .field("backing", &self.backing)
            .finish()
    }
}

impl<T> From<Signal<T>> for ReadSignal<T> {
    fn from(signal: Signal<T>) -> Self {
        Self {
            backing: ReadBacking::Signal(signal),
        }
    }
}

impl<T> From<Memo<T>> for ReadSignal<T> {
    fn from(memo: Memo<T>) -> Self {
        Self {
            backing: ReadBacking::Memo(memo),
        }
    }
}

impl<T: 'static> ReadSignal<T> {
    /// Read a clone of the current value, subscribing the active observer if any.
    pub fn get(self) -> T
    where
        T: Clone,
    {
        match self.backing {
            ReadBacking::Signal(sig) => sig.get(),
            ReadBacking::Memo(memo) => memo.get(),
        }
    }

    /// Read a clone of the current value without subscribing the active observer.
    pub fn get_untracked(self) -> T
    where
        T: Clone,
    {
        match self.backing {
            ReadBacking::Signal(sig) => sig.get_untracked(),
            ReadBacking::Memo(memo) => memo.get_untracked(),
        }
    }

    /// Read a clone of the current value if alive in the active runtime, without subscribing.
    pub fn try_get(self) -> Option<T>
    where
        T: Clone,
    {
        match self.backing {
            ReadBacking::Signal(sig) => sig.try_get(),
            ReadBacking::Memo(memo) => memo.try_get(),
        }
    }

    /// Borrow the current value inside `f`, subscribing the active observer if any.
    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        match self.backing {
            ReadBacking::Signal(sig) => sig.with(f),
            ReadBacking::Memo(memo) => memo.with(f),
        }
    }

    /// Borrow the current value inside `f` without subscribing the active observer.
    pub fn with_untracked<R>(self, f: impl FnOnce(&T) -> R) -> R {
        match self.backing {
            ReadBacking::Signal(sig) => sig.with_untracked(f),
            ReadBacking::Memo(memo) => memo.with_untracked(f),
        }
    }

    /// Borrow the current value if alive in the active runtime, without subscribing.
    pub fn try_with<R>(self, f: impl FnOnce(&T) -> R) -> Option<R> {
        match self.backing {
            ReadBacking::Signal(sig) => sig.try_with(f),
            ReadBacking::Memo(memo) => memo.try_with(f),
        }
    }

    /// Whether the underlying signal or memo is still alive in the active runtime.
    pub fn is_alive(self) -> bool {
        match self.backing {
            ReadBacking::Signal(sig) => sig.is_alive(),
            ReadBacking::Memo(memo) => memo.is_alive(),
        }
    }
}

impl<T: 'static> ReadSignal<Vec<T>> {
    /// Return the vector length while subscribing the active observer if any.
    pub fn len(self) -> usize {
        self.with(Vec::len)
    }

    /// Return whether the vector is empty while subscribing the active observer if any.
    pub fn is_empty(self) -> bool {
        self.with(Vec::is_empty)
    }
}

impl<T: 'static> ReadSignal<Option<T>> {
    /// Return whether the option is `Some` while subscribing the active observer if any.
    pub fn is_some(self) -> bool {
        self.with(Option::is_some)
    }

    /// Return whether the option is `None` while subscribing the active observer if any.
    pub fn is_none(self) -> bool {
        self.with(Option::is_none)
    }
}

impl ReadSignal<String> {
    /// Return the byte length of the string while subscribing the active observer if any.
    pub fn len(self) -> usize {
        self.with(String::len)
    }

    /// Return whether the string is empty while subscribing the active observer if any.
    pub fn is_empty(self) -> bool {
        self.with(String::is_empty)
    }
}

impl<T: fmt::Display + 'static> fmt::Display for ReadSignal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.with(|value| fmt::Display::fmt(value, f))
    }
}
