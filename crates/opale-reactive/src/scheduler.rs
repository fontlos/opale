//! Push-pull reactive scheduling: dependency tracking, memo verification, batching, and effect flushing.

use std::rc::Rc;

use crate::arena::SlotKey;
use crate::graph::{NodeState, ObserverKey, SourceKey};
use crate::runtime::RuntimeInner;

// 单次 flush 允许的最大微队列迭代轮数, 防止 Effect 循环互相写入导致死循环.
const MAX_FLUSH_ITERATIONS: usize = 100;

struct TrackGuard<'a>(&'a RuntimeInner);

impl Drop for TrackGuard<'_> {
    fn drop(&mut self) {
        let _ = self.0.tracking.borrow_mut().pop();
    }
}

struct OwnerScopeGuard<'a>(&'a RuntimeInner);

impl Drop for OwnerScopeGuard<'_> {
    fn drop(&mut self) {
        let _ = self.0.owners.borrow_mut().pop();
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

        // 先清旧依赖边并取出计算闭包, 释放 graph 借用后再切回所属作用域运行用户闭包.
        let (owner_scope, compute) = {
            let mut graph = self.graph.borrow_mut();
            graph.clear_observer_dependencies(ObserverKey::Memo(key));
            let Some(node) = graph.memos.get(key) else {
                panic!("cannot access a disposed Memo");
            };
            (node.owner_scope, Rc::clone(&node.compute))
        };

        let changed = {
            self.owners.borrow_mut().push(owner_scope);
            let _owner_guard = OwnerScopeGuard(self);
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

        let (owner_scope, callback) = {
            let mut graph = self.graph.borrow_mut();
            graph.clear_observer_dependencies(ObserverKey::Effect(key));
            let Some(node) = graph.effects.get_mut(key) else {
                return;
            };
            // 先标 Clean 再跑闭包: 若闭包内部修改自身依赖的信号, 会重新标 Dirty 并进入下一轮迭代.
            node.state = NodeState::Clean;
            (node.owner_scope, Rc::clone(&node.callback))
        };

        // 切回 Effect 原始所属作用域, 保证重跑时 use_context() 与新建资源不漂移到 root_scope.
        self.owners.borrow_mut().push(owner_scope);
        let _owner_guard = OwnerScopeGuard(self);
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
