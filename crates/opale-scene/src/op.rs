//! Drawing instruction enum stored inside [`Scene`](crate::Scene) and [`SceneFragment`].

use std::ops::Range;
use std::sync::Arc;

use kurbo::{Affine, Rect, RoundedRect, Stroke};
use peniko::{Brush, Fill, ImageQuality};

use crate::resource::{FontId, ImageId, PathId};
use crate::{BoxShadow, Layer, SceneFragment};

/// A single self-contained drawing operation in a [`Scene`](crate::Scene) or [`SceneFragment`].
///
/// Every primitive stores its own transform snapshot so backends do not need
/// to reconstruct a transform stack during replay.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum DrawOp {
    /// Fill an axis-aligned rectangle.
    FillRect {
        /// The rectangle in user space.
        rect: Rect,
        /// The fill brush.
        brush: Brush,
        /// The transform applied to `rect`.
        transform: Affine,
    },
    /// Fill a rounded rectangle without pre-tessellating to a path.
    FillRoundedRect {
        /// The rounded rectangle in user space.
        rrect: RoundedRect,
        /// The fill brush.
        brush: Brush,
        /// The transform applied to `rrect`.
        transform: Affine,
    },
    /// Stroke the outline of a rounded rectangle.
    StrokeRoundedRect {
        /// The rounded rectangle in user space.
        rrect: RoundedRect,
        /// Stroke thickness in logical pixels.
        stroke_width: f64,
        /// The stroke brush.
        brush: Brush,
        /// The transform applied to `rrect`.
        transform: Affine,
    },
    /// Render a drop or inset shadow around a rounded rectangle.
    BoxShadow {
        /// The base rounded rectangle casting or containing the shadow.
        rrect: RoundedRect,
        /// Shadow geometry and color parameters.
        shadow: BoxShadow,
        /// The transform applied to `rrect` and `shadow`.
        transform: Affine,
    },
    /// Fill a path stored in the scene's path pool.
    FillPath {
        /// Index of the path in the owning scene or fragment's path pool.
        path: PathId,
        /// Winding rule used to fill the path.
        fill_rule: Fill,
        /// The fill brush.
        brush: Brush,
        /// The transform applied to the path.
        transform: Affine,
    },
    /// Stroke a path stored in the scene's path pool.
    StrokePath {
        /// Index of the path in the owning scene or fragment's path pool.
        path: PathId,
        /// Stroke parameters.
        stroke: Stroke,
        /// The stroke brush.
        brush: Brush,
        /// The transform applied to the path.
        transform: Affine,
    },
    /// Draw an uploaded image resource into `rect`.
    DrawImage {
        /// Identifier of an image uploaded to the renderer.
        image: ImageId,
        /// Destination rectangle in user space.
        rect: Rect,
        /// Opacity multiplier in `0.0..=1.0`.
        opacity: f32,
        /// Sampling filter quality when scaling the image (`Low` = nearest, `Medium` = bilinear, `High` = bicubic).
        quality: ImageQuality,
        /// The transform applied to `rect`.
        transform: Affine,
    },
    /// Draw a run of positioned glyphs referencing the scene's glyph pool.
    DrawGlyphRun {
        /// Identifier of the font resource.
        font: FontId,
        /// Font size in logical pixels.
        font_size: f32,
        /// Slice range into the owning scene or fragment's glyph buffer.
        glyphs: Range<u32>,
        /// Slice range into the owning scene or fragment's normalized variation coordinate buffer.
        normalized_coords: Range<u32>,
        /// Optional per-glyph transform (such as synthetic oblique skew).
        glyph_transform: Option<Affine>,
        /// Whether glyph hinting should be applied when supported by the backend.
        hint: bool,
        /// The fill brush.
        brush: Brush,
        /// The transform applied to the run.
        transform: Affine,
    },
    /// Push a compositing layer (clip shape, group opacity, and blend mode).
    PushLayer {
        /// Layer compositing parameters.
        layer: Layer,
        /// The transform applied to `layer.clip`.
        transform: Affine,
    },
    /// Pop the most recently pushed compositing layer.
    PopLayer,
    /// Replay a cached immutable [`SceneFragment`] under `transform`.
    IncludeFragment {
        /// The cached display list fragment.
        fragment: Arc<SceneFragment>,
        /// Additional outer transform composed ahead of the fragment's ops.
        transform: Affine,
    },
}
