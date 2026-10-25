//! Runtime ownership, scoped thread-local entry, and hierarchical `ScopeId` management.

use std::any::Any;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::arena::{Arena, SlotKey};
use crate::graph::{DepGraph, MemoCompute, ObserverKey, TypedMemo};
use crate::{EffectId, Memo, Signal};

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

pub(crate) struct ScopeNode {
    parent: Option<SlotKey>,
    children: Vec<SlotKey>,
    signals: Vec<SlotKey>,
    memos: Vec<SlotKey>,
    effects: Vec<SlotKey>,
    cleanups: Vec<Box<dyn FnOnce()>>,
}

impl ScopeNode {
    fn new(parent: Option<SlotKey>) -> Self {
        Self {
            parent,
            children: Vec::new(),
            signals: Vec::new(),
            memos: Vec::new(),
            effects: Vec::new(),
            cleanups: Vec::new(),
        }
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
        };
        (inner, root_key)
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
        let key = self.graph.borrow_mut().insert_memo(compute);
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
            let key = self.graph.borrow_mut().insert_effect(callback);
            scope_node.effects.push(key);
            key
        };
        // 首次注册 Effect 时若不在 batch/flush 中, 立即执行一次以建立初始依赖订阅.
        self.maybe_flush();
        key
    }

    pub(crate) fn dispose_scope(&self, root: SlotKey) {
        // 先在极短借用期内把整棵子作用域树从 arena 中拆出, 再执行用户清理与 Drop,
        // 避免 on_cleanup 或 Drop 内部重入访问 runtime 引发 RefCell 借用冲突.
        let mut cleanups_lifo: Vec<Box<dyn FnOnce()>> = Vec::new();
        let mut signal_keys: Vec<SlotKey> = Vec::new();
        let mut memo_keys: Vec<SlotKey> = Vec::new();
        let mut effect_keys: Vec<SlotKey> = Vec::new();

        {
            let mut scopes = self.scopes.borrow_mut();
            if !scopes.contains(root) {
                return;
            }

            if let Some(parent_key) = scopes.get(root).and_then(|node| node.parent)
                && let Some(parent) = scopes.get_mut(parent_key)
            {
                parent.children.retain(|&child| child != root);
            }

            // 后序收集: 子作用域先于父作用域清理, 同级按 LIFO 逆序清理.
            let mut order = Vec::new();
            collect_post_order(&scopes, root, &mut order);

            for key in order {
                if let Some(mut node) = scopes.remove(key) {
                    while let Some(cleanup) = node.cleanups.pop() {
                        cleanups_lifo.push(cleanup);
                    }
                    effect_keys.extend(node.effects);
                    memo_keys.extend(node.memos);
                    signal_keys.extend(node.signals);
                }
            }
        }

        // 先注销 Effect 与 Memo 及其依赖边, 确保后续清理或信号释放不会误触发已卸载的 Effect.
        let (removed_effects, removed_memos) = {
            let mut graph = self.graph.borrow_mut();
            let effects: Vec<_> = effect_keys
                .into_iter()
                .filter_map(|key| graph.remove_effect(key))
                .collect();
            let memos: Vec<_> = memo_keys
                .into_iter()
                .filter_map(|key| graph.remove_memo(key))
                .collect();
            for &sig_key in &signal_keys {
                graph.remove_signal_subscribers(sig_key);
            }
            (effects, memos)
        };

        for cleanup in cleanups_lifo {
            cleanup();
        }

        let removed_values: Vec<Rc<RefCell<dyn Any>>> = {
            let mut signals = self.signals.borrow_mut();
            signal_keys
                .into_iter()
                .filter_map(|key| signals.remove(key).map(|slot| slot.value))
                .collect()
        };

        drop(removed_effects);
        drop(removed_memos);
        drop(removed_values);
    }
}

fn collect_post_order(scopes: &Arena<ScopeNode>, key: SlotKey, out: &mut Vec<SlotKey>) {
    if let Some(node) = scopes.get(key) {
        // 逆序遍历子节点, 保证后创建的子作用域先清理 (LIFO).
        for &child in node.children.iter().rev() {
            collect_post_order(scopes, child, out);
        }
        out.push(key);
    }
}

struct EnterGuard;

impl Drop for EnterGuard {
    fn drop(&mut self) {
        ACTIVE_RUNTIMES.with(|stack| {
            let _ = stack.borrow_mut().pop();
        });
    }
}

pub(crate) fn with_current_runtime<R>(f: impl FnOnce(&RuntimeInner) -> R) -> R {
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
    f: impl FnOnce(&RuntimeInner) -> R,
) -> R {
    with_current_runtime(|runtime| {
        if runtime.id != expected_id {
            panic!("reactive handle belongs to a different ReactiveRuntime");
        }
        f(runtime)
    })
}

pub(crate) fn try_with_active_runtime<R>(
    expected_id: RuntimeId,
    f: impl FnOnce(&RuntimeInner) -> Option<R>,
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
    _not_send_sync: PhantomData<*const ()>,
}

impl ReactiveRuntime {
    /// Create a brand-new isolated reactive runtime with a root scope.
    pub fn new() -> Self {
        let id = RuntimeId::next();
        let (inner, root_key) = RuntimeInner::new(id);
        Self {
            inner: Rc::new(inner),
            root_scope: ScopeId::new(id, root_key),
            _not_send_sync: PhantomData,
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
        let _guard = EnterGuard;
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
}

impl Default for ReactiveRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ReactiveRuntime {
    fn drop(&mut self) {
        // 销毁运行时时自动级联清理根作用域下的全部回调, 订阅与值.
        self.enter(|| {
            self.inner.dispose_scope(self.root_scope.key);
        });
    }
}

/// A lightweight `Copy` handle identifying a lifetime scope in a [`ReactiveRuntime`].
///
/// Disposing a `ScopeId` cascades bottom-up to all child scopes, unsubscribes
/// owned effects and memos, runs [`on_cleanup`](ScopeId::on_cleanup) callbacks
/// in LIFO order, and frees all owned signals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScopeId {
    runtime_id: RuntimeId,
    key: SlotKey,
    _not_send_sync: PhantomData<*const ()>,
}

impl ScopeId {
    pub(crate) const fn new(runtime_id: RuntimeId, key: SlotKey) -> Self {
        Self {
            runtime_id,
            key,
            _not_send_sync: PhantomData,
        }
    }

    /// Create a child scope that will be automatically disposed when `self` is disposed.
    pub fn child(self) -> ScopeId {
        with_active_runtime(self.runtime_id, |rt| {
            let mut scopes = rt.scopes.borrow_mut();
            if !scopes.contains(self.key) {
                panic!("cannot create child scope under a disposed ScopeId");
            }
            let child_key = scopes.insert(ScopeNode::new(Some(self.key)));
            if let Some(parent) = scopes.get_mut(self.key) {
                parent.children.push(child_key);
            }
            ScopeId::new(self.runtime_id, child_key)
        })
    }

    /// Allocate a reactive [`Signal`] owned by this scope.
    pub fn signal<T: 'static>(self, value: T) -> Signal<T> {
        with_active_runtime(self.runtime_id, |rt| {
            let key = rt.create_signal(self.key, value);
            Signal::new(self.runtime_id, key)
        })
    }

    /// Allocate a lazy, glitch-free derived [`Memo`] owned by this scope.
    pub fn memo<T: PartialEq + 'static>(self, f: impl Fn() -> T + 'static) -> Memo<T> {
        with_active_runtime(self.runtime_id, |rt| {
            let key = rt.create_memo(self.key, f);
            Memo::new(self.runtime_id, key)
        })
    }

    /// Register a reactive side effect owned by this scope.
    ///
    /// Runs once immediately (or at the end of an active `batch`) to record
    /// initial dependencies, and re-runs whenever any dependency changes.
    pub fn effect(self, f: impl FnMut() + 'static) -> EffectId {
        with_active_runtime(self.runtime_id, |rt| {
            let key = rt.create_effect(self.key, f);
            EffectId::new(self.runtime_id, key)
        })
    }

    /// Register a callback to run in LIFO order when this scope is disposed.
    pub fn on_cleanup(self, f: impl FnOnce() + 'static) {
        with_active_runtime(self.runtime_id, |rt| {
            let mut scopes = rt.scopes.borrow_mut();
            let Some(node) = scopes.get_mut(self.key) else {
                panic!("cannot register cleanup on a disposed ScopeId");
            };
            node.cleanups.push(Box::new(f));
        });
    }

    /// Dispose this scope and all descendant scopes. Calling dispose twice is a no-op.
    pub fn dispose(self) {
        with_active_runtime(self.runtime_id, |rt| {
            rt.dispose_scope(self.key);
        });
    }

    /// Whether this scope is still alive in the active runtime.
    pub fn is_alive(self) -> bool {
        try_with_active_runtime(self.runtime_id, |rt| {
            Some(rt.scopes.borrow().contains(self.key))
        })
        .unwrap_or(false)
    }
}
