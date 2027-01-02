//! Push-pull reactive scheduling: dependency tracking, memo verification, batching, and effect flushing.

use std::mem::DropGuard;
use std::rc::Rc;

use crate::arena::SlotKey;
use crate::graph::{NodeState, ObserverKey, SourceKey};
use crate::runtime::RuntimeInner;

// 单次 flush 允许的最大微队列迭代轮数, 防止 Effect 循环互相写入导致死循环.
const MAX_FLUSH_ITERATIONS: usize = 100;

impl RuntimeInner {
    fn push_tracking(&self, observer: Option<ObserverKey>) -> impl Drop {
        self.tracking.borrow_mut().push(observer);
        DropGuard::new(self, |rt| {
            let _ = rt.tracking.borrow_mut().pop();
        })
    }

    pub(crate) fn track_source(&self, source: SourceKey, version: u64) {
        let active = self.tracking.borrow().last().copied().flatten();
        if let Some(observer) = active {
            self.graph
                .borrow_mut()
                .record_dependency(observer, source, version);
        }
    }

    pub(crate) fn run_untracked<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = self.push_tracking(None);
        f()
    }

    pub(crate) fn run_batch<R>(&self, f: impl FnOnce() -> R) -> R {
        self.graph.borrow_mut().batch_depth += 1;
        let result = {
            let _guard = DropGuard::new(self, |rt| {
                let mut graph = rt.graph.borrow_mut();
                graph.batch_depth = graph.batch_depth.saturating_sub(1);
            });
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
        // 仅在 Check 状态克隆依赖表, Clean/Dirty 热路径零堆分配.
        let (state, version, deps) = {
            let graph = self.graph.borrow();
            let Some(node) = graph.memos.get(key) else {
                panic!("cannot access a disposed Memo");
            };
            let deps = (node.state == NodeState::Check).then(|| node.dependencies.clone());
            (node.state, node.version, deps)
        };

        let needs_recompute = match state {
            NodeState::Clean => return version,
            NodeState::Dirty => true,
            NodeState::Check => self.any_dependency_changed(deps.as_deref().unwrap_or(&[])),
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
            let _owner_guard = self.push_owner_scope(owner_scope);
            let _guard = self.push_tracking(Some(ObserverKey::Memo(key)));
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
                graph.propagate_dirty(SourceKey::Memo(key));
            }
            new_version
        } else {
            version
        }
    }

    /// Execute queued effects in deterministic creation order until quiescence.
    pub(crate) fn flush(&self) {
        let mut batch = {
            let mut graph = self.graph.borrow_mut();
            if graph.flushing {
                return;
            }
            graph.flushing = true;
            std::mem::take(&mut graph.flush_batch)
        };
        let _flush_guard = DropGuard::new(self, |rt| {
            rt.graph.borrow_mut().flushing = false;
        });

        let mut iterations = 0usize;
        loop {
            {
                let mut graph = self.graph.borrow_mut();
                if graph.pending_effects.is_empty() {
                    batch.clear();
                    graph.flush_batch = batch;
                    break;
                }
                batch.clear();
                batch.append(&mut graph.pending_effects);
                // 按创建顺序稳定执行, 保证同批 Effect 顺序可预测.
                batch.sort_by_key(|&key| {
                    graph
                        .effects
                        .get(key)
                        .map_or(u64::MAX, |effect| effect.order)
                });
            }

            iterations += 1;
            if iterations > MAX_FLUSH_ITERATIONS {
                self.graph.borrow_mut().pending_effects.clear();
                panic!(
                    "reactive effect cycle detected: exceeded {MAX_FLUSH_ITERATIONS} flush iterations"
                );
            }

            for effect_key in batch.drain(..) {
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
            let deps = (node.state == NodeState::Check).then(|| node.dependencies.clone());
            (node.state, deps)
        };

        let should_run = match state {
            NodeState::Clean => false,
            NodeState::Dirty => true,
            NodeState::Check => self.any_dependency_changed(deps.as_deref().unwrap_or(&[])),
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
        let _owner_guard = self.push_owner_scope(owner_scope);
        let _guard = self.push_tracking(Some(ObserverKey::Effect(key)));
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
