//! Hierarchical lifetime scopes (`ScopeId`) and cascading bottom-up disposal.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::arena::{Arena, SlotKey};
use crate::runtime::{RuntimeId, RuntimeInner, try_with_active_runtime, with_active_runtime};
use crate::{EffectId, Memo, Signal};

pub(crate) struct ScopeNode {
    pub(crate) parent: Option<SlotKey>,
    pub(crate) children: Vec<SlotKey>,
    pub(crate) signals: Vec<SlotKey>,
    pub(crate) memos: Vec<SlotKey>,
    pub(crate) effects: Vec<SlotKey>,
    pub(crate) cleanups: Vec<Box<dyn FnOnce()>>,
    pub(crate) contexts: HashMap<TypeId, Box<dyn Any>>,
}

impl ScopeNode {
    pub(crate) fn new(parent: Option<SlotKey>) -> Self {
        Self {
            parent,
            children: Vec::new(),
            signals: Vec::new(),
            memos: Vec::new(),
            effects: Vec::new(),
            cleanups: Vec::new(),
            contexts: HashMap::new(),
        }
    }
}

impl RuntimeInner {
    pub(crate) fn dispose_scope(&self, root: SlotKey) {
        // 先在极短借用期内把整棵子作用域树从 arena 中拆出, 再执行用户清理与 Drop,
        // 避免 on_cleanup 或 Drop 内部重入访问 runtime 引发 RefCell 借用冲突.
        let mut cleanups_lifo: Vec<Box<dyn FnOnce()>> = Vec::new();
        let mut signal_keys: Vec<SlotKey> = Vec::new();
        let mut memo_keys: Vec<SlotKey> = Vec::new();
        let mut effect_keys: Vec<SlotKey> = Vec::new();
        let mut removed_contexts: Vec<Box<dyn Any>> = Vec::new();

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
                    removed_contexts.extend(node.contexts.into_values());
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
                .iter()
                .filter_map(|&key| signals.remove(key).map(|slot| slot.value))
                .collect()
        };

        // 释放信号槽后唤醒等待这些信号的 async Future, 使它们立刻观测到销毁并返回 false.
        self.wake_signals_waiters(&signal_keys);

        drop(removed_effects);
        drop(removed_memos);
        drop(removed_values);
        drop(removed_contexts);
    }
}

fn collect_post_order(scopes: &Arena<ScopeNode>, root: SlotKey, out: &mut Vec<SlotKey>) {
    // 显式栈迭代后序遍历: 子先于父, 同级 LIFO 逆序, 避免深层 UI 树递归爆栈.
    let mut stack = vec![(root, false)];
    while let Some((key, expanded)) = stack.pop() {
        if expanded {
            out.push(key);
            continue;
        }
        let Some(node) = scopes.get(key) else {
            continue;
        };
        stack.push((key, true));
        for &child in &node.children {
            stack.push((child, false));
        }
    }
}

/// A lightweight `Copy` handle identifying a lifetime scope in a [`ReactiveRuntime`](crate::ReactiveRuntime).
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

    pub(crate) const fn key(self) -> SlotKey {
        self.key
    }

    /// Execute `f` with this scope bound as the active owner scope.
    ///
    /// Calls to [`create_signal`](crate::create_signal), [`create_memo`](crate::create_memo),
    /// [`create_effect`](crate::create_effect), and [`on_cleanup`](crate::on_cleanup) inside
    /// `f` will belong to `self` and be disposed with it. Nested calls restore
    /// the previous owner automatically even if `f` panics.
    pub fn run<R>(self, f: impl FnOnce() -> R) -> R {
        with_active_runtime(self.runtime_id, |rt| rt.run_in_scope(self.key, f))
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
    pub fn create_signal<T: 'static>(self, value: T) -> Signal<T> {
        with_active_runtime(self.runtime_id, |rt| {
            let key = rt.create_signal(self.key, value);
            Signal::new(self.runtime_id, key)
        })
    }

    /// Allocate a lazy, glitch-free derived [`Memo`] owned by this scope.
    pub fn create_memo<T: PartialEq + 'static>(self, f: impl Fn() -> T + 'static) -> Memo<T> {
        with_active_runtime(self.runtime_id, |rt| {
            let key = rt.create_memo(self.key, f);
            Memo::new(self.runtime_id, key)
        })
    }

    /// Register a reactive side effect owned by this scope.
    ///
    /// Runs once immediately (or at the end of an active `batch`) to record
    /// initial dependencies, and re-runs whenever any dependency changes.
    pub fn create_effect(self, f: impl FnMut() + 'static) -> EffectId {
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

    /// Provide a typed context value on this scope, shadowing any ancestor value of type `T`.
    ///
    /// Descendant scopes retrieve the nearest value via [`use_context`](ScopeId::use_context).
    pub fn provide_context<T: 'static>(self, value: T) {
        with_active_runtime(self.runtime_id, |rt| {
            let mut scopes = rt.scopes.borrow_mut();
            let Some(node) = scopes.get_mut(self.key) else {
                panic!("cannot provide context on a disposed ScopeId");
            };
            node.contexts.insert(TypeId::of::<T>(), Box::new(value));
        });
    }

    /// Look up the nearest typed context value of type `T` walking up from this scope to root.
    ///
    /// Returns `None` if no ancestor provides `T` or if this scope has been disposed.
    pub fn use_context<T: Clone + 'static>(self) -> Option<T> {
        try_with_active_runtime(self.runtime_id, |rt| {
            let scopes = rt.scopes.borrow();
            let type_id = TypeId::of::<T>();
            let mut cursor = Some(self.key);
            while let Some(key) = cursor {
                let node = scopes.get(key)?;
                if let Some(found) = node.contexts.get(&type_id)
                    && let Some(typed) = found.downcast_ref::<T>()
                {
                    return Some(typed.clone());
                }
                cursor = node.parent;
            }
            None
        })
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
