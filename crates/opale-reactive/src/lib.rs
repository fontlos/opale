//! Fine-grained reactive runtime for Opale.
//!
//! `opale-reactive` provides an owned, single-threaded (`!Send`), zero-`unsafe`
//! reactive runtime built on generational arenas, scoped thread-local entry,
//! and a glitch-free push-pull dependency graph (`Signal`, `Memo`, `Effect`,
//! `ScopeId`, `batch`, and `untracked`).

mod arena;
mod effect;
mod future;
mod graph;
mod memo;
mod read;
mod runtime;
mod scheduler;
mod scope;
mod signal;

#[cfg(test)]
mod tests;

pub use effect::EffectId;
pub use future::SignalChanged;
pub use memo::Memo;
pub use read::ReadSignal;
pub use runtime::{
    ReactiveRuntime, batch, create_effect, create_memo, create_signal, current_scope, on_cleanup,
    provide_context, untracked, use_context,
};
pub use scope::ScopeId;
pub use signal::Signal;
