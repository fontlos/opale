//! Runtime ownership and scoped thread-local entry for [`ReactiveRuntime`].

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::DropGuard;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::Waker;

use crate::ScopeId;
#[cfg(test)]
use crate::Signal;
use crate::arena::{Arena, SlotKey};
use crate::graph::{DepGraph, MemoCompute, ObserverKey, TypedMemo};
use crate::scope::ScopeNode;

static NEXT_RUNTIME_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    // 作用域 thread-local 运行时栈: 由 App/测试通过 Runtime::enter 临时压栈, 零全局可变单例.
    static ACTIVE_RUNTIMES: RefCell<Vec<Rc<RuntimeInner>>> = const { RefCell::new(Vec::new()) };
}

/// Unique identifier distinguishing isolated [`ReactiveRuntime`] instances.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RuntimeId(u64);

impl RuntimeId {
    fn next() -> Self {
        Self(NEXT_RUNTIME_ID.fetch_add(1, Ordering::Relaxed))
    }
}

pub(crate) struct SignalSlot {
    pub(crate) value: Rc<RefCell<dyn Any>>,
    pub(crate) version: u64,
}

// 异步等待者侧表与计数哨兵: 普通同步 Signal 零字节增长, 无等待者时热路径 O(1) 短路.
pub(crate) struct SignalWakers {
    map: RefCell<HashMap<SlotKey, Vec<(u64, Waker)>>>,
    count: Cell<usize>,
    next_id: Cell<u64>,
}

impl SignalWakers {
    fn new() -> Self {
        Self {
            map: RefCell::new(HashMap::new()),
            count: Cell::new(0),
            next_id: Cell::new(1),
        }
    }

    pub(crate) fn register(&self, key: SlotKey, sub_id: &mut Option<u64>, waker: &Waker) {
        let mut map = self.map.borrow_mut();
        let entry = map.entry(key).or_default();
        if let Some(existing_id) = *sub_id {
            if let Some((_, existing_waker)) = entry.iter_mut().find(|(id, _)| *id == existing_id) {
                if !existing_waker.will_wake(waker) {
                    existing_waker.clone_from(waker);
                }
                return;
            }
            entry.push((existing_id, waker.clone()));
            self.count.set(self.count.get() + 1);
            return;
        }

        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1).max(1));
        *sub_id = Some(id);
        entry.push((id, waker.clone()));
        self.count.set(self.count.get() + 1);
    }

    pub(crate) fn unregister(&self, key: SlotKey, sub_id: u64) {
        if self.count.get() == 0 {
            return;
        }
        let mut map = self.map.borrow_mut();
        let Some(list) = map.get_mut(&key) else {
            return;
        };
        let before = list.len();
        list.retain(|(id, _)| *id != sub_id);
        let removed = before - list.len();
        if list.is_empty() {
            map.remove(&key);
        }
        if removed > 0 {
            self.count.set(self.count.get().saturating_sub(removed));
        }
    }

    pub(crate) fn wake(&self, key: SlotKey) {
        if self.count.get() == 0 {
            return;
        }
        let wakers = {
            let mut map = self.map.borrow_mut();
            let Some(list) = map.remove(&key) else {
                return;
            };
            self.count.set(self.count.get().saturating_sub(list.len()));
            list
        };
        for (_, waker) in wakers {
            waker.wake();
        }
    }

    pub(crate) fn wake_all(&self, keys: &[SlotKey]) {
        if self.count.get() == 0 || keys.is_empty() {
            return;
        }
        let wakers = {
            let mut map = self.map.borrow_mut();
            let mut drained = Vec::new();
            for &key in keys {
                if let Some(list) = map.remove(&key) {
                    drained.extend(list);
                }
            }
            self.count
                .set(self.count.get().saturating_sub(drained.len()));
            drained
        };
        for (_, waker) in wakers {
            waker.wake();
        }
    }

    pub(crate) fn trim_idle(&self) {
        let mut map = self.map.borrow_mut();
        map.retain(|_, list| !list.is_empty());
        if map.capacity() > map.len().saturating_mul(2).max(16) {
            map.shrink_to_fit();
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.count.get()
    }
}

/// Internal runtime storage split into independent `RefCell` buckets to avoid
/// nested borrow conflicts when reading or writing signals inside closures.
pub(crate) struct RuntimeInner {
    pub(crate) id: RuntimeId,
    pub(crate) signals: RefCell<Arena<SignalSlot>>,
    pub(crate) scopes: RefCell<Arena<ScopeNode>>,
    pub(crate) graph: RefCell<DepGraph>,
    pub(crate) tracking: RefCell<Vec<Option<ObserverKey>>>,
    pub(crate) owners: RefCell<Vec<SlotKey>>,
    pub(crate) wakers: SignalWakers,
}

impl RuntimeInner {
    fn new(id: RuntimeId) -> (Self, SlotKey) {
        let mut scopes = Arena::new();
        let root_key = scopes.insert(ScopeNode::new(None));
        let inner = Self {
            id,
            signals: RefCell::new(Arena::new()),
            scopes: RefCell::new(scopes),
            graph: RefCell::new(DepGraph::new()),
            tracking: RefCell::new(Vec::new()),
            owners: RefCell::new(vec![root_key]),
            wakers: SignalWakers::new(),
        };
        (inner, root_key)
    }

    pub(crate) fn current_owner(&self) -> ScopeId {
        let owners = self.owners.borrow();
        let Some(&key) = owners.last() else {
            unreachable!("owner scope stack always retains the root scope");
        };
        ScopeId::new(self.id, key)
    }

    pub(crate) fn run_in_scope<R>(&self, scope_key: SlotKey, f: impl FnOnce() -> R) -> R {
        if !self.scopes.borrow().contains(scope_key) {
            panic!("cannot run inside a disposed ScopeId");
        }
        let _guard = self.push_owner_scope(scope_key);
        f()
    }

    pub(crate) fn push_owner_scope(&self, scope_key: SlotKey) -> impl Drop {
        self.owners.borrow_mut().push(scope_key);
        DropGuard::new(self, |rt| {
            let _ = rt.owners.borrow_mut().pop();
        })
    }

    pub(crate) fn create_signal<T: 'static>(&self, scope: SlotKey, value: T) -> SlotKey {
        let mut scopes = self.scopes.borrow_mut();
        let Some(scope_node) = scopes.get_mut(scope) else {
            panic!("cannot create signal in a disposed ScopeId");
        };
        let key = self.signals.borrow_mut().insert(SignalSlot {
            value: Rc::new(RefCell::new(value)),
            version: 0,
        });
        scope_node.signals.push(key);
        key
    }

    pub(crate) fn create_memo<T: PartialEq + 'static>(
        &self,
        scope: SlotKey,
        f: impl Fn() -> T + 'static,
    ) -> SlotKey {
        let mut scopes = self.scopes.borrow_mut();
        let Some(scope_node) = scopes.get_mut(scope) else {
            panic!("cannot create memo in a disposed ScopeId");
        };
        let compute: Rc<RefCell<dyn MemoCompute>> = Rc::new(RefCell::new(TypedMemo::new(f)));
        let key = self.graph.borrow_mut().insert_memo(scope, compute);
        scope_node.memos.push(key);
        key
    }

    pub(crate) fn create_effect(&self, scope: SlotKey, f: impl FnMut() + 'static) -> SlotKey {
        let key = {
            let mut scopes = self.scopes.borrow_mut();
            let Some(scope_node) = scopes.get_mut(scope) else {
                panic!("cannot create effect in a disposed ScopeId");
            };
            let callback: Rc<RefCell<dyn FnMut()>> = Rc::new(RefCell::new(f));
            let key = self.graph.borrow_mut().insert_effect(scope, callback);
            scope_node.effects.push(key);
            key
        };
        // 首次注册 Effect 时若不在 batch/flush 中, 立即执行一次以建立初始依赖订阅.
        self.maybe_flush();
        key
    }
}

pub(crate) fn with_current_runtime<R>(f: impl FnOnce(&Rc<RuntimeInner>) -> R) -> R {
    let runtime = ACTIVE_RUNTIMES.with(|stack| {
        let stack = stack.borrow();
        let Some(active) = stack.last() else {
            panic!("reactive operation called outside ReactiveRuntime::enter");
        };
        Rc::clone(active)
    });
    f(&runtime)
}

pub(crate) fn with_active_runtime<R>(
    expected_id: RuntimeId,
    f: impl FnOnce(&Rc<RuntimeInner>) -> R,
) -> R {
    with_current_runtime(|runtime| {
        if runtime.id != expected_id {
            panic!("reactive handle belongs to a different ReactiveRuntime");
        }
        f(runtime)
    })
}

pub(crate) fn try_with_active_runtime_rc<R>(
    expected_id: RuntimeId,
    f: impl FnOnce(&Rc<RuntimeInner>) -> Option<R>,
) -> Option<R> {
    let runtime = ACTIVE_RUNTIMES.with(|stack| {
        let stack = stack.borrow();
        stack.last().cloned()
    })?;

    if runtime.id != expected_id {
        return None;
    }

    f(&runtime)
}

pub(crate) fn try_with_active_runtime<R>(
    expected_id: RuntimeId,
    f: impl FnOnce(&RuntimeInner) -> Option<R>,
) -> Option<R> {
    try_with_active_runtime_rc(expected_id, |runtime| f(runtime))
}

/// Return the active owner [`ScopeId`] within the entered [`ReactiveRuntime`].
///
/// Defaults to [`ReactiveRuntime::root_scope`] and tracks nested calls to
/// [`ScopeId::run`]. Must be called inside [`ReactiveRuntime::enter`].
pub fn current_scope() -> ScopeId {
    with_current_runtime(|rt| rt.current_owner())
}

/// Allocate a reactive [`Signal`](crate::Signal) owned by the [`current_scope`].
///
/// Must be called inside [`ReactiveRuntime::enter`].
pub fn create_signal<T: 'static>(value: T) -> crate::Signal<T> {
    current_scope().create_signal(value)
}

/// Allocate a lazy, glitch-free derived [`Memo`](crate::Memo) owned by the [`current_scope`].
///
/// Must be called inside [`ReactiveRuntime::enter`].
pub fn create_memo<T: PartialEq + 'static>(f: impl Fn() -> T + 'static) -> crate::Memo<T> {
    current_scope().create_memo(f)
}

/// Register a reactive side effect owned by the [`current_scope`].
///
/// Must be called inside [`ReactiveRuntime::enter`].
pub fn create_effect(f: impl FnMut() + 'static) -> crate::EffectId {
    current_scope().create_effect(f)
}

/// Register a LIFO cleanup callback owned by the [`current_scope`].
///
/// Must be called inside [`ReactiveRuntime::enter`].
pub fn on_cleanup(f: impl FnOnce() + 'static) {
    current_scope().on_cleanup(f);
}

/// Provide a typed context value on the [`current_scope`], visible to this scope and its descendants.
///
/// Must be called inside [`ReactiveRuntime::enter`].
pub fn provide_context<T: 'static>(value: T) {
    current_scope().provide_context(value);
}

/// Look up the nearest typed context value of type `T` starting at the [`current_scope`].
///
/// Must be called inside [`ReactiveRuntime::enter`].
pub fn use_context<T: Clone + 'static>() -> Option<T> {
    current_scope().use_context()
}

/// Execute `f` while coalescing all signal writes into a single flush on exit.
///
/// Must be called inside [`ReactiveRuntime::enter`].
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    with_current_runtime(|rt| rt.run_batch(f))
}

/// Execute `f` with automatic dependency tracking suspended.
///
/// Must be called inside [`ReactiveRuntime::enter`].
pub fn untracked<R>(f: impl FnOnce() -> R) -> R {
    with_current_runtime(|rt| rt.run_untracked(f))
}

/// An owned, single-threaded reactive runtime.
///
/// `ReactiveRuntime` is `!Send` and `!Sync` and must live on the UI thread.
/// Call [`ReactiveRuntime::enter`] to bind this runtime as the active context
/// for the duration of a closure.
///
/// ```compile_fail
/// use opale_reactive::ReactiveRuntime;
/// fn assert_send<T: Send>() {}
/// assert_send::<ReactiveRuntime>();
/// ```
pub struct ReactiveRuntime {
    inner: Rc<RuntimeInner>,
    root_scope: ScopeId,
}

impl ReactiveRuntime {
    /// Create a brand-new isolated reactive runtime with a root scope.
    pub fn new() -> Self {
        let id = RuntimeId::next();
        let (inner, root_key) = RuntimeInner::new(id);
        Self {
            inner: Rc::new(inner),
            root_scope: ScopeId::new(id, root_key),
        }
    }

    /// Return the root [`ScopeId`] owned by this runtime.
    pub const fn root_scope(&self) -> ScopeId {
        self.root_scope
    }

    /// Execute `f` with this runtime active on the current thread.
    ///
    /// Nested calls to `enter` are supported and restored automatically even
    /// if `f` panics.
    pub fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        ACTIVE_RUNTIMES.with(|stack| {
            stack.borrow_mut().push(Rc::clone(&self.inner));
        });
        let _guard = DropGuard::new((), |()| {
            ACTIVE_RUNTIMES.with(|stack| {
                let _ = stack.borrow_mut().pop();
            });
        });
        f()
    }

    /// Enter this runtime and coalesce all signal writes inside `f` into a single flush.
    pub fn batch<R>(&self, f: impl FnOnce() -> R) -> R {
        self.enter(|| self.inner.run_batch(f))
    }

    /// Enter this runtime and flush any queued effects immediately.
    pub fn flush(&self) {
        self.enter(|| self.inner.flush());
    }

    /// Reclaim trailing vacant arena slots and excess scratch capacity during idle periods.
    pub fn trim_idle(&self) {
        if let Ok(mut signals) = self.inner.signals.try_borrow_mut() {
            signals.compact_tail();
        }
        if let Ok(mut scopes) = self.inner.scopes.try_borrow_mut() {
            scopes.compact_tail();
        }
        if let Ok(mut graph) = self.inner.graph.try_borrow_mut() {
            graph.trim_idle();
        }
        if let Ok(mut tracking) = self.inner.tracking.try_borrow_mut()
            && tracking.capacity() > tracking.len().saturating_mul(2).max(32)
        {
            tracking.shrink_to_fit();
        }
        if let Ok(mut owners) = self.inner.owners.try_borrow_mut()
            && owners.capacity() > owners.len().saturating_mul(2).max(32)
        {
            owners.shrink_to_fit();
        }
        self.inner.wakers.trim_idle();
    }

    #[cfg(test)]
    pub(crate) fn live_signal_count(&self) -> usize {
        self.inner.signals.borrow().len()
    }

    #[cfg(test)]
    pub(crate) fn live_scope_count(&self) -> usize {
        self.inner.scopes.borrow().len()
    }

    #[cfg(test)]
    pub(crate) fn live_memo_count(&self) -> usize {
        self.inner.graph.borrow().memos.len()
    }

    #[cfg(test)]
    pub(crate) fn live_effect_count(&self) -> usize {
        self.inner.graph.borrow().effects.len()
    }

    #[cfg(test)]
    pub(crate) fn signal_subscriber_count<T: 'static>(&self, signal: Signal<T>) -> usize {
        self.inner
            .graph
            .borrow()
            .subscribers
            .get(&crate::graph::SourceKey::Signal(signal.key()))
            .map_or(0, Vec::len)
    }

    #[cfg(test)]
    pub(crate) fn active_signal_waker_count(&self) -> usize {
        self.inner.wakers.len()
    }
}

impl Default for ReactiveRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for ReactiveRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("ReactiveRuntime");
        s.field("root_scope", &self.root_scope);
        if let Ok(scopes) = self.inner.scopes.try_borrow() {
            s.field("scopes", &scopes.len());
        }
        if let Ok(signals) = self.inner.signals.try_borrow() {
            s.field("signals", &signals.len());
        }
        if let Ok(graph) = self.inner.graph.try_borrow() {
            s.field("memos", &graph.memos.len());
            s.field("effects", &graph.effects.len());
        }
        s.finish()
    }
}

impl Drop for ReactiveRuntime {
    fn drop(&mut self) {
        // 销毁运行时时自动级联清理根作用域下的全部回调, 订阅与值.
        self.enter(|| {
            self.inner.dispose_scope(self.root_scope.key());
        });
    }
}
