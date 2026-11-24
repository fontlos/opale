//! Fine-grained reactive runtime for Opale.
//!
//! `opale-reactive` provides an owned, single-threaded (`!Send`), zero-`unsafe`
//! reactive runtime built on generational arenas, scoped thread-local entry,
//! and a glitch-free push-pull dependency graph (`Signal`, `Memo`, `Effect`,
//! `ScopeId`, `batch`, and `untracked`).

mod arena;
mod effect;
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
pub use memo::Memo;
pub use read::ReadSignal;
pub use runtime::{
    ReactiveRuntime, batch, current_scope, effect, memo, on_cleanup, signal, untracked,
};
pub use scope::ScopeId;
pub use signal::Signal;
