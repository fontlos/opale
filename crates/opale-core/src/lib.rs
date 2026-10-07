//! The Opale core.
//!
//! This crate owns the retained widget tree, event routing, layout driving,
//! invalidation and frame scheduling.

// 作为核心, 只依赖于契约 crate (`opale-signal`, `opale-scene`, `opale-text`, `opale-platform`)
// 不依赖 runner, renderer 或平台实现.

mod window;

pub use kurbo::Size;
pub use window::WindowConfig;
