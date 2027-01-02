//! High-level GUI display list intermediate representation for Opale.
//!
//! The headless engine records drawing primitives into [`Scene`] (or reusable
//! [`SceneFragment`] subtrees) using logical pixel coordinates, and render
//! backends consume the recorded stream without calling back into the engine.
//! Both [`Scene`] and [`SceneFragment`] are `Send + Sync`.
//!
//! Color helpers live in [`color`] and uploaded/pooled resource descriptors
//! live in [`resource`], while core display-list primitives are re-exported at
//! the crate root.

pub mod color;
pub mod layer;
pub mod op;
pub mod resource;
mod scene;

#[cfg(test)]
mod tests;

pub use color::Color;
pub use kurbo::{
    Affine, BezPath, Cap, Join, Point, Rect, RoundedRect, RoundedRectRadii, Size, Stroke, Vec2,
};
pub use layer::{BoxShadow, ClipShape, Layer};
pub use op::DrawOp;
pub use peniko::{BlendMode, Brush, ColorStop, Fill, Gradient, ImageQuality};
pub use scene::{Scene, SceneFragment};
