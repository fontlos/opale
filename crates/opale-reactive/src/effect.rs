//! Reactive [`EffectId`] handle for disposable side effects.

use std::marker::PhantomData;

use crate::arena::SlotKey;
use crate::runtime::{RuntimeId, try_with_active_runtime, with_active_runtime};

/// A lightweight `Copy` handle identifying a reactive effect owned by a [`ScopeId`](crate::ScopeId).
///
/// Effects are disposed automatically when their owning scope is disposed, or
/// earlier by calling [`EffectId::dispose`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EffectId {
    runtime_id: RuntimeId,
    key: SlotKey,
    _not_send_sync: PhantomData<*const ()>,
}

impl EffectId {
    pub(crate) const fn new(runtime_id: RuntimeId, key: SlotKey) -> Self {
        Self {
            runtime_id,
            key,
            _not_send_sync: PhantomData,
        }
    }

    /// Cancel this effect immediately and remove all of its upstream subscriptions.
    ///
    /// Calling `dispose` on an already disposed effect is a no-op.
    pub fn dispose(self) {
        let removed = with_active_runtime(self.runtime_id, |rt| {
            rt.graph.borrow_mut().remove_effect(self.key)
        });
        drop(removed);
    }

    /// Whether this effect is still registered and active in the active runtime.
    pub fn is_alive(self) -> bool {
        try_with_active_runtime(self.runtime_id, |rt| {
            Some(rt.graph.borrow().effects.contains(self.key))
        })
        .unwrap_or(false)
    }
}
