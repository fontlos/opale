//! The Opale engine.
//!
//! This crate owns the retained widget tree, event routing, layout driving,
//! invalidation and frame scheduling. It depends only on the contract crates
//! (`opale-signal`, `opale-scene`, `opale-text`, `opale-platform`), never on a
//! runner, renderer or platform implementation.

mod window;

pub use kurbo::Size;
pub use window::WindowConfig;
