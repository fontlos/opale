//! The Opale headless UI engine.
//!
//! This crate owns the generational-arena retained [`UiTree`], native
//! [`layout::BoxConstraints`] incremental layout, Z-order hit-testing,
//! focus/capture management, three-phase event dispatch, deferred
//! [`PatchQueue`], cached scene-fragment painting, accessibility
//! ([`a11y::Semantics`]), and the multi-window headless [`Engine`].

mod arena;
mod context;
mod dirty;
mod engine;

pub mod a11y;
pub mod event;
pub mod layout;
pub mod patch;
pub mod tree;
pub mod widget;

pub use engine::{Engine, PreparedFrame};
pub use event::UiEvent;
pub use patch::PatchQueue;
pub use tree::{NodeId, UiTree};
pub use widget::Widget;
