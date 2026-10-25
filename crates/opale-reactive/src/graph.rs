//! Push-pull glitch-free dependency graph for signals, memos, and effects.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::arena::{Arena, SlotKey};
use crate::runtime::RuntimeInner;

// 单次 flush 允许的最大微队列迭代轮数, 防止 Effect 循环互相写入导致死循环.
const MAX_FLUSH_ITERATIONS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SourceKey {
    Signal(SlotKey),
    Memo(SlotKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ObserverKey {
    Memo(SlotKey),
    Effect(SlotKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NodeState {
    Clean,
    Check,
    Dirty,
}

/// Type-erased recomputation closure stored for a [`Memo`](crate::Memo).
pub(crate) trait MemoCompute {
    /// Recompute the memo value and return `true` if the value changed (or initialized).
    fn recompute(&mut self) -> bool;
    /// Access the cached value as `&dyn Any`.
    fn value_any(&self) -> Option<&dyn Any>;
}

pub(crate) struct TypedMemo<T, F> {
    compute: F,
    cached: Option<T>,
}

impl<T, F> TypedMemo<T, F> {
    pub(crate) fn new(compute: F) -> Self {
        Self {
            compute,
            cached: None,
        }
    }
}

impl<T, F> MemoCompute for TypedMemo<T, F>
where
    T: PartialEq + 'static,
    F: Fn() -> T + 'static,
{
    fn recompute(&mut self) -> bool {
        let next = (self.compute)();
        let changed = match &self.cached {
            Some(prev) => *prev != next,
            None => true,
        };
        if changed {
            self.cached = Some(next);
        }
        changed
    }

    fn value_any(&self) -> Option<&dyn Any> {
        self.cached.as_ref().map(|v| v as &dyn Any)
    }
}

pub(crate) struct MemoNode {
    pub(crate) state: NodeState,
    pub(crate) version: u64,
    pub(crate) dependencies: Vec<(SourceKey, u64)>,
    pub(crate) compute: Rc<RefCell<dyn MemoCompute>>,
}

pub(crate) struct EffectNode {
    pub(crate) order: u64,
    pub(crate) state: NodeState,
    pub(crate) dependencies: Vec<(SourceKey, u64)>,
    pub(crate) callback: Rc<RefCell<dyn FnMut()>>,
}

/// Dependency edges, memo/effect arenas, and micro-queue scheduling state.
pub(crate) struct DepGraph {
    pub(crate) memos: Arena<MemoNode>,
    pub(crate) effects: Arena<EffectNode>,
    pub(crate) subscribers: HashMap<SourceKey, Vec<ObserverKey>>,
    pub(crate) pending_effects: Vec<SlotKey>,
    pub(crate) batch_depth: usize,
    pub(crate) flushing: bool,
    next_effect_order: u64,
}

impl DepGraph {
    pub(crate) fn new() -> Self {
        Self {
            memos: Arena::new(),
            effects: Arena::new(),
            subscribers: HashMap::new(),
            pending_effects: Vec::new(),
            batch_depth: 0,
            flushing: false,
            next_effect_order: 1,
        }
    }

    pub(crate) fn insert_memo(&mut self, compute: Rc<RefCell<dyn MemoCompute>>) -> SlotKey {
        self.memos.insert(MemoNode {
            state: NodeState::Dirty,
            version: 0,
            dependencies: Vec::new(),
            compute,
        })
    }

    pub(crate) fn insert_effect(&mut self, callback: Rc<RefCell<dyn FnMut()>>) -> SlotKey {
        let order = self.next_effect_order;
        self.next_effect_order = self.next_effect_order.wrapping_add(1);
        let key = self.effects.insert(EffectNode {
            order,
            state: NodeState::Dirty,
            dependencies: Vec::new(),
            callback,
        });
        self.enqueue_effect(key);
        key
    }

    pub(crate) fn record_dependency(
        &mut self,
        observer: ObserverKey,
        source: SourceKey,
        version: u64,
    ) {
        let deps = match observer {
            ObserverKey::Memo(key) => self.memos.get_mut(key).map(|m| &mut m.dependencies),
            ObserverKey::Effect(key) => self.effects.get_mut(key).map(|e| &mut e.dependencies),
        };
        let Some(deps) = deps else {
            return;
        };

        if let Some((_, recorded_ver)) = deps.iter_mut().find(|(s, _)| *s == source) {
            *recorded_ver = version;
        } else {
            deps.push((source, version));
        }

        let subs = self.subscribers.entry(source).or_default();
        if !subs.contains(&observer) {
            subs.push(observer);
        }
    }

    pub(crate) fn clear_observer_dependencies(&mut self, observer: ObserverKey) {
        let old_deps = match observer {
            ObserverKey::Memo(key) => self
                .memos
                .get_mut(key)
                .map(|m| std::mem::take(&mut m.dependencies)),
            ObserverKey::Effect(key) => self
                .effects
                .get_mut(key)
                .map(|e| std::mem::take(&mut e.dependencies)),
        };

        if let Some(old_deps) = old_deps {
            for (source, _) in old_deps {
                if let Some(subs) = self.subscribers.get_mut(&source) {
                    subs.retain(|&obs| obs != observer);
                    if subs.is_empty() {
                        self.subscribers.remove(&source);
                    }
                }
            }
        }
    }

    /// Push phase: mark direct dependents `Dirty`, transitive dependents `Check`,
    /// and enqueue reached effects without running any user code yet.
    pub(crate) fn propagate_dirty(&mut self, source: SourceKey) {
        let Some(direct_subs) = self.subscribers.get(&source).cloned() else {
            return;
        };

        for sub in direct_subs {
            self.mark_observer(sub, NodeState::Dirty);
        }
    }

    fn mark_observer(&mut self, observer: ObserverKey, target_state: NodeState) {
        match observer {
            ObserverKey::Memo(key) => {
                let Some(memo) = self.memos.get_mut(key) else {
                    return;
                };
                // 只允许 Clean -> Check -> Dirty 单向升级, 不降级已标 Dirty 的节点.
                let upgraded = match (memo.state, target_state) {
                    (NodeState::Dirty, _) => false,
                    (NodeState::Check, NodeState::Check) => false,
                    (NodeState::Clean, _) | (NodeState::Check, NodeState::Dirty) => {
                        memo.state = target_state;
                        true
                    }
                    (_, NodeState::Clean) => false,
                };
                if upgraded
                    && let Some(downstream) = self.subscribers.get(&SourceKey::Memo(key)).cloned()
                {
                    for next in downstream {
                        self.mark_observer(next, NodeState::Check);
                    }
                }
            }
            ObserverKey::Effect(key) => {
                let Some(effect) = self.effects.get_mut(key) else {
                    return;
                };
                match (effect.state, target_state) {
                    (NodeState::Dirty, _) => {}
                    (NodeState::Clean, _) | (NodeState::Check, NodeState::Dirty) => {
                        effect.state = target_state;
                    }
                    _ => {}
                }
                self.enqueue_effect(key);
            }
        }
    }

    pub(crate) fn enqueue_effect(&mut self, key: SlotKey) {
        if !self.pending_effects.contains(&key) {
            self.pending_effects.push(key);
        }
    }

    pub(crate) fn remove_memo(&mut self, key: SlotKey) -> Option<Rc<RefCell<dyn MemoCompute>>> {
        self.clear_observer_dependencies(ObserverKey::Memo(key));
        self.subscribers.remove(&SourceKey::Memo(key));
        self.memos.remove(key).map(|node| node.compute)
    }

    pub(crate) fn remove_effect(&mut self, key: SlotKey) -> Option<Rc<RefCell<dyn FnMut()>>> {
        self.clear_observer_dependencies(ObserverKey::Effect(key));
        self.pending_effects.retain(|&pending| pending != key);
        self.effects.remove(key).map(|node| node.callback)
    }

    pub(crate) fn remove_signal_subscribers(&mut self, key: SlotKey) {
        self.subscribers.remove(&SourceKey::Signal(key));
    }
}

struct TrackGuard<'a>(&'a RuntimeInner);

impl Drop for TrackGuard<'_> {
    fn drop(&mut self) {
        let _ = self.0.tracking.borrow_mut().pop();
    }
}

struct FlushGuard<'a>(&'a RuntimeInner);

impl Drop for FlushGuard<'_> {
    fn drop(&mut self) {
        self.0.graph.borrow_mut().flushing = false;
    }
}

impl RuntimeInner {
    pub(crate) fn track_source(&self, source: SourceKey, version: u64) {
        let active = self.tracking.borrow().last().copied().flatten();
        if let Some(observer) = active {
            self.graph
                .borrow_mut()
                .record_dependency(observer, source, version);
        }
    }

    pub(crate) fn run_untracked<R>(&self, f: impl FnOnce() -> R) -> R {
        self.tracking.borrow_mut().push(None);
        let _guard = TrackGuard(self);
        f()
    }

    pub(crate) fn run_batch<R>(&self, f: impl FnOnce() -> R) -> R {
        self.graph.borrow_mut().batch_depth += 1;
        struct BatchGuard<'a>(&'a RuntimeInner);
        impl Drop for BatchGuard<'_> {
            fn drop(&mut self) {
                let mut graph = self.0.graph.borrow_mut();
                graph.batch_depth = graph.batch_depth.saturating_sub(1);
            }
        }

        let result = {
            let _guard = BatchGuard(self);
            f()
        };

        self.maybe_flush();
        result
    }

    pub(crate) fn maybe_flush(&self) {
        let should_flush = {
            let graph = self.graph.borrow();
            graph.batch_depth == 0 && !graph.flushing && !graph.pending_effects.is_empty()
        };
        if should_flush {
            self.flush();
        }
    }

    /// Pull phase for a memo: ensure its cached value is up-to-date and glitch-free.
    pub(crate) fn ensure_memo_fresh(&self, key: SlotKey) -> u64 {
        let (state, version, deps) = {
            let graph = self.graph.borrow();
            let Some(node) = graph.memos.get(key) else {
                panic!("cannot access a disposed Memo");
            };
            (node.state, node.version, node.dependencies.clone())
        };

        let needs_recompute = match state {
            NodeState::Clean => return version,
            NodeState::Dirty => true,
            NodeState::Check => self.any_dependency_changed(&deps),
        };

        if !needs_recompute {
            let mut graph = self.graph.borrow_mut();
            if let Some(node) = graph.memos.get_mut(key) {
                node.state = NodeState::Clean;
                return node.version;
            }
            return version;
        }

        // 先清旧依赖边并取出计算闭包, 释放 graph 借用后再运行用户闭包.
        let compute = {
            let mut graph = self.graph.borrow_mut();
            graph.clear_observer_dependencies(ObserverKey::Memo(key));
            let Some(node) = graph.memos.get(key) else {
                panic!("cannot access a disposed Memo");
            };
            Rc::clone(&node.compute)
        };

        let changed = {
            self.tracking
                .borrow_mut()
                .push(Some(ObserverKey::Memo(key)));
            let _guard = TrackGuard(self);
            let mut compute_ref = compute.try_borrow_mut().unwrap_or_else(|_| {
                panic!("cyclic Memo evaluation detected");
            });
            compute_ref.recompute()
        };

        let mut graph = self.graph.borrow_mut();
        if let Some(node) = graph.memos.get_mut(key) {
            node.state = NodeState::Clean;
            if changed {
                node.version = node.version.wrapping_add(1);
            }
            let new_version = node.version;
            if changed {
                // Memo 确实变化时, 将直接下游从 Check 升级为 Dirty.
                if let Some(subs) = graph.subscribers.get(&SourceKey::Memo(key)).cloned() {
                    for sub in subs {
                        graph.mark_observer(sub, NodeState::Dirty);
                    }
                }
            }
            new_version
        } else {
            version
        }
    }

    /// Execute queued effects in deterministic creation order until quiescence.
    pub(crate) fn flush(&self) {
        {
            let mut graph = self.graph.borrow_mut();
            if graph.flushing {
                return;
            }
            graph.flushing = true;
        }
        let _flush_guard = FlushGuard(self);

        let mut iterations = 0usize;
        loop {
            let batch: Vec<SlotKey> = {
                let mut graph = self.graph.borrow_mut();
                if graph.pending_effects.is_empty() {
                    break;
                }
                let mut pending = std::mem::take(&mut graph.pending_effects);
                // 按创建顺序稳定执行, 保证同批 Effect 顺序可预测.
                pending.sort_by_key(|&key| {
                    graph
                        .effects
                        .get(key)
                        .map_or(u64::MAX, |effect| effect.order)
                });
                pending
            };

            iterations += 1;
            if iterations > MAX_FLUSH_ITERATIONS {
                self.graph.borrow_mut().pending_effects.clear();
                panic!(
                    "reactive effect cycle detected: exceeded {MAX_FLUSH_ITERATIONS} flush iterations"
                );
            }

            for effect_key in batch {
                self.run_effect_if_needed(effect_key);
            }
        }
    }

    fn run_effect_if_needed(&self, key: SlotKey) {
        let (state, deps) = {
            let graph = self.graph.borrow();
            let Some(node) = graph.effects.get(key) else {
                // 可能已被同一轮前面执行的 Effect 销毁了所属 Scope.
                return;
            };
            (node.state, node.dependencies.clone())
        };

        let should_run = match state {
            NodeState::Clean => false,
            NodeState::Dirty => true,
            NodeState::Check => self.any_dependency_changed(&deps),
        };

        if !should_run {
            let mut graph = self.graph.borrow_mut();
            if let Some(node) = graph.effects.get_mut(key) {
                node.state = NodeState::Clean;
            }
            return;
        }

        let callback = {
            let mut graph = self.graph.borrow_mut();
            graph.clear_observer_dependencies(ObserverKey::Effect(key));
            let Some(node) = graph.effects.get_mut(key) else {
                return;
            };
            // 先标 Clean 再跑闭包: 若闭包内部修改自身依赖的信号, 会重新标 Dirty 并进入下一轮迭代.
            node.state = NodeState::Clean;
            Rc::clone(&node.callback)
        };

        self.tracking
            .borrow_mut()
            .push(Some(ObserverKey::Effect(key)));
        let _guard = TrackGuard(self);
        let mut cb = callback.try_borrow_mut().unwrap_or_else(|_| {
            panic!("re-entrant execution of the same Effect is not allowed");
        });
        (cb)();
    }

    fn any_dependency_changed(&self, deps: &[(SourceKey, u64)]) -> bool {
        for &(source, recorded_ver) in deps {
            let current_ver = match source {
                SourceKey::Signal(sig_key) => self
                    .signals
                    .borrow()
                    .get(sig_key)
                    .map_or(recorded_ver.wrapping_add(1), |s| s.version),
                SourceKey::Memo(memo_key) => {
                    if !self.graph.borrow().memos.contains(memo_key) {
                        recorded_ver.wrapping_add(1)
                    } else {
                        self.ensure_memo_fresh(memo_key)
                    }
                }
            };
            if current_ver != recorded_ver {
                return true;
            }
        }
        false
    }
}
