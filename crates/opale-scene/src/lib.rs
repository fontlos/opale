//! High-level GUI display list intermediate representation for Opale.
//!
//! The headless engine records drawing primitives into [`Scene`] (or reusable
//! [`SceneFragment`] subtrees) using logical pixel coordinates, and render
//! backends consume the recorded stream without calling back into the engine.
//! Both [`Scene`] and [`SceneFragment`] are `Send + Sync`.

mod color;
mod layer;
mod op;
mod resource;
mod scene;

#[cfg(test)]
mod tests;

pub use color::{hex, rgb, rgba};
pub use kurbo::{Affine, BezPath, Point, Rect, RoundedRect, RoundedRectRadii, Size, Stroke, Vec2};
pub use layer::{BoxShadow, ClipShape, Layer};
pub use op::DrawOp;
pub use peniko::{BlendMode, Brush, Color, Fill};
pub use resource::{
    FontData, FontId, GlyphRunOptions, ImageData, ImageId, PathId, PositionedGlyph,
};
pub use scene::{Scene, SceneFragment};
