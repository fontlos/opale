//! Dependency graph storage and push-phase dirty propagation for signals, memos, and effects.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::arena::{Arena, SlotKey};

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
    pub(crate) owner_scope: SlotKey,
    pub(crate) state: NodeState,
    pub(crate) version: u64,
    pub(crate) dependencies: Vec<(SourceKey, u64)>,
    pub(crate) compute: Rc<RefCell<dyn MemoCompute>>,
}

pub(crate) type EffectCallback = Rc<RefCell<dyn FnMut()>>;

pub(crate) struct EffectNode {
    pub(crate) owner_scope: SlotKey,
    pub(crate) order: u64,
    pub(crate) state: NodeState,
    pub(crate) dependencies: Vec<(SourceKey, u64)>,
    pub(crate) callback: EffectCallback,
}

/// Dependency edges, memo/effect arenas, and micro-queue scheduling state.
pub(crate) struct DepGraph {
    pub(crate) memos: Arena<MemoNode>,
    pub(crate) effects: Arena<EffectNode>,
    pub(crate) subscribers: HashMap<SourceKey, Vec<ObserverKey>>,
    pub(crate) pending_effects: Vec<SlotKey>,
    // 复用脏位传播与 flush 批次缓冲, 消除信号写入与调度热路径堆分配.
    dirty_worklist: Vec<(ObserverKey, NodeState)>,
    pub(crate) flush_batch: Vec<SlotKey>,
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
            dirty_worklist: Vec::new(),
            flush_batch: Vec::new(),
            batch_depth: 0,
            flushing: false,
            next_effect_order: 1,
        }
    }

    pub(crate) fn insert_memo(
        &mut self,
        owner_scope: SlotKey,
        compute: Rc<RefCell<dyn MemoCompute>>,
    ) -> SlotKey {
        self.memos.insert(MemoNode {
            owner_scope,
            state: NodeState::Dirty,
            version: 0,
            dependencies: Vec::new(),
            compute,
        })
    }

    pub(crate) fn insert_effect(
        &mut self,
        owner_scope: SlotKey,
        callback: EffectCallback,
    ) -> SlotKey {
        let order = self.next_effect_order;
        self.next_effect_order = self.next_effect_order.wrapping_add(1);
        let key = self.effects.insert(EffectNode {
            owner_scope,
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
        let Some(direct_subs) = self.subscribers.get(&source) else {
            return;
        };
        if direct_subs.is_empty() {
            return;
        }
        self.dirty_worklist.clear();
        self.dirty_worklist.extend(
            direct_subs
                .iter()
                .copied()
                .map(|sub| (sub, NodeState::Dirty)),
        );
        self.drain_dirty_worklist();
    }

    fn drain_dirty_worklist(&mut self) {
        // 复用持久化显式栈迭代传播脏位, 避免深层派生图递归爆栈与每次写入堆分配.
        while let Some((observer, target_state)) = self.dirty_worklist.pop() {
            match observer {
                ObserverKey::Memo(key) => {
                    let Some(memo) = self.memos.get_mut(key) else {
                        continue;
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
                        && let Some(downstream) = self.subscribers.get(&SourceKey::Memo(key))
                    {
                        for &next in downstream {
                            self.dirty_worklist.push((next, NodeState::Check));
                        }
                    }
                }
                ObserverKey::Effect(key) => {
                    let Some(effect) = self.effects.get_mut(key) else {
                        continue;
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

    pub(crate) fn remove_effect(&mut self, key: SlotKey) -> Option<(SlotKey, EffectCallback)> {
        self.clear_observer_dependencies(ObserverKey::Effect(key));
        self.pending_effects.retain(|&pending| pending != key);
        self.effects
            .remove(key)
            .map(|node| (node.owner_scope, node.callback))
    }

    pub(crate) fn remove_signal_subscribers(&mut self, key: SlotKey) {
        self.subscribers.remove(&SourceKey::Signal(key));
    }

    pub(crate) fn trim_idle(&mut self) {
        fn trim_vec<T>(buf: &mut Vec<T>) {
            let threshold = buf.len().saturating_mul(2).max(64);
            if buf.capacity() > threshold {
                buf.shrink_to_fit();
            }
        }
        self.memos.compact_tail();
        self.effects.compact_tail();
        self.subscribers.retain(|_, list| !list.is_empty());
        if self.subscribers.capacity() > self.subscribers.len().saturating_mul(2).max(32) {
            self.subscribers.shrink_to_fit();
        }
        trim_vec(&mut self.pending_effects);
        trim_vec(&mut self.dirty_worklist);
        trim_vec(&mut self.flush_batch);
    }
}
