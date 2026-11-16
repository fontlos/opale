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
mod runtime;
mod scheduler;
mod scope;
mod signal;

#[cfg(test)]
mod tests;

pub use effect::EffectId;
pub use memo::Memo;
pub use runtime::{ReactiveRuntime, batch, untracked};
pub use scope::ScopeId;
pub use signal::Signal;
