//! High-level GUI display list intermediate representation for Opale.
//!
//! The headless engine records drawing primitives into [`Scene`] (or reusable
//! [`SceneFragment`] subtrees) using logical pixel coordinates, and render
//! backends consume the recorded stream without calling back into the engine.
//! Both [`Scene`] and [`SceneFragment`] are `Send + Sync`.

mod types;

use std::ops::Range;
use std::sync::Arc;

pub use kurbo::{Affine, BezPath, Point, Rect, RoundedRect, RoundedRectRadii, Size, Stroke, Vec2};
pub use peniko::{BlendMode, Brush, Color, Fill};
pub use types::{BoxShadow, ClipShape, FontId, ImageData, ImageId, Layer, PathId, PositionedGlyph};

/// A single self-contained drawing operation in a [`Scene`] or [`SceneFragment`].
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

/// An immutable, thread-safe display list fragment cached for subtree paint reuse.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneFragment {
    ops: Vec<DrawOp>,
    paths: Vec<BezPath>,
    glyphs: Vec<PositionedGlyph>,
}

impl SceneFragment {
    /// Recorded operations inside this fragment.
    pub fn ops(&self) -> &[DrawOp] {
        &self.ops
    }

    /// Look up a path referenced by [`DrawOp::FillPath`], [`DrawOp::StrokePath`],
    /// or [`ClipShape::Path`] inside this fragment.
    pub fn path(&self, id: PathId) -> Option<&BezPath> {
        self.paths.get(id.index())
    }

    /// Look up a glyph slice referenced by [`DrawOp::DrawGlyphRun`].
    pub fn glyphs(&self, range: Range<u32>) -> Option<&[PositionedGlyph]> {
        self.glyphs.get(range.start as usize..range.end as usize)
    }

    /// Number of recorded operations.
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    /// Whether this fragment contains no drawing operations.
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

/// A mutable display list builder for recording one frame or subtree fragment.
#[derive(Clone, Debug)]
pub struct Scene {
    ops: Vec<DrawOp>,
    // 路径与字形存入侧缓冲区, 保持 DrawOp 紧凑并减少热点原语的堆分配.
    paths: Vec<BezPath>,
    glyphs: Vec<PositionedGlyph>,
    // revision 仅在内容变更 (含 clear) 时单调递增, 用于后端缓存键.
    revision: u64,
    transform: Affine,
    transform_stack: Vec<Affine>,
    layer_depth: usize,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            ops: Vec::new(),
            paths: Vec::new(),
            glyphs: Vec::new(),
            revision: 0,
            transform: Affine::IDENTITY,
            transform_stack: Vec::new(),
            layer_depth: 0,
        }
    }
}

impl PartialEq for Scene {
    fn eq(&self, other: &Self) -> bool {
        // revision 只服务于缓存, 不参与语义内容相等比较.
        self.ops == other.ops
            && self.paths == other.paths
            && self.glyphs == other.glyphs
            && self.transform == other.transform
            && self.transform_stack == other.transform_stack
            && self.layer_depth == other.layer_depth
    }
}

impl Scene {
    /// Create an empty scene.
    pub fn new() -> Self {
        Self::default()
    }

    /// Monotonic revision counter incremented on every content change or [`clear`](Scene::clear).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Recorded drawing operations in replay order.
    pub fn ops(&self) -> &[DrawOp] {
        &self.ops
    }

    /// Look up a path stored in this scene's path pool.
    pub fn path(&self, id: PathId) -> Option<&BezPath> {
        self.paths.get(id.index())
    }

    /// Look up a glyph slice stored in this scene's glyph pool.
    pub fn glyphs(&self, range: Range<u32>) -> Option<&[PositionedGlyph]> {
        self.glyphs.get(range.start as usize..range.end as usize)
    }

    /// Number of recorded drawing operations.
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    /// Whether the scene has no operations.
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// The current active transform.
    pub fn transform(&self) -> Affine {
        self.transform
    }

    /// The number of currently open compositing layers.
    pub fn layer_depth(&self) -> usize {
        self.layer_depth
    }

    /// Record a filled axis-aligned rectangle.
    pub fn fill_rect(&mut self, rect: Rect, brush: impl Into<Brush>) {
        self.push(DrawOp::FillRect {
            rect,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Record a filled rounded rectangle.
    pub fn fill_rounded_rect(&mut self, rrect: RoundedRect, brush: impl Into<Brush>) {
        self.push(DrawOp::FillRoundedRect {
            rrect,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Record a stroked rounded rectangle outline.
    pub fn stroke_rounded_rect(
        &mut self,
        rrect: RoundedRect,
        stroke_width: f64,
        brush: impl Into<Brush>,
    ) {
        self.push(DrawOp::StrokeRoundedRect {
            rrect,
            stroke_width: stroke_width.max(0.0),
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Record a box shadow around `rrect`.
    pub fn box_shadow(&mut self, rrect: RoundedRect, shadow: BoxShadow) {
        self.push(DrawOp::BoxShadow {
            rrect,
            shadow,
            transform: self.transform,
        });
    }

    /// Record a filled path using the non-zero winding rule.
    pub fn fill_path(&mut self, path: BezPath, brush: impl Into<Brush>) {
        self.fill_path_with_rule(path, Fill::NonZero, brush);
    }

    /// Record a filled path with an explicit winding rule.
    pub fn fill_path_with_rule(&mut self, path: BezPath, fill_rule: Fill, brush: impl Into<Brush>) {
        let path = self.intern_path(path);
        self.push(DrawOp::FillPath {
            path,
            fill_rule,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Record a stroked path.
    pub fn stroke_path(&mut self, path: BezPath, stroke: Stroke, brush: impl Into<Brush>) {
        let path = self.intern_path(path);
        self.push(DrawOp::StrokePath {
            path,
            stroke,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Record drawing an uploaded image resource into `rect`.
    pub fn draw_image(&mut self, image: ImageId, rect: Rect, opacity: f32) {
        let opacity = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.push(DrawOp::DrawImage {
            image,
            rect,
            opacity,
            transform: self.transform,
        });
    }

    /// Record a positioned glyph run into the scene's glyph pool.
    pub fn draw_glyph_run(
        &mut self,
        font: FontId,
        font_size: f32,
        glyphs: &[PositionedGlyph],
        brush: impl Into<Brush>,
    ) {
        if glyphs.is_empty() {
            return;
        }
        let start = u32::try_from(self.glyphs.len()).unwrap_or(u32::MAX);
        self.glyphs.extend_from_slice(glyphs);
        let end = u32::try_from(self.glyphs.len()).unwrap_or(u32::MAX);
        self.push(DrawOp::DrawGlyphRun {
            font,
            font_size: font_size.max(0.0),
            glyphs: start..end,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Push a compositing layer (`clip`, `opacity`, `blend_mode`).
    pub fn push_layer(&mut self, layer: Layer) {
        self.push(DrawOp::PushLayer {
            layer,
            transform: self.transform,
        });
        self.layer_depth += 1;
    }

    /// Convenience helper to push a rectangular clipping layer.
    pub fn push_clip_rect(&mut self, rect: Rect) {
        self.push_layer(Layer::clip_rect(rect));
    }

    /// Convenience helper to push a rounded-rectangle clipping layer.
    pub fn push_clip_rounded_rect(&mut self, rrect: RoundedRect) {
        self.push_layer(Layer::clip_rounded_rect(rrect));
    }

    /// Convenience helper to push a path clipping layer.
    pub fn push_clip_path(&mut self, path: BezPath) {
        let path_id = self.intern_path(path);
        self.push_layer(Layer::new().with_clip(ClipShape::Path(path_id)));
    }

    /// Pop the most recently pushed compositing layer.
    ///
    /// Returns `false` if no layer is currently open.
    pub fn pop_layer(&mut self) -> bool {
        if self.layer_depth == 0 {
            return false;
        }
        self.layer_depth -= 1;
        self.push(DrawOp::PopLayer);
        true
    }

    /// Push a transform composed on the right of the current transform (`current * transform`).
    ///
    /// Does not emit a [`DrawOp`] or increment [`revision`](Scene::revision).
    pub fn push_transform(&mut self, transform: Affine) {
        self.transform_stack.push(self.transform);
        self.transform *= transform;
    }

    /// Pop the most recently pushed transform.
    ///
    /// Returns `false` if the transform stack is empty.
    pub fn pop_transform(&mut self) -> bool {
        let Some(previous) = self.transform_stack.pop() else {
            return false;
        };
        self.transform = previous;
        true
    }

    /// Include a cached immutable [`SceneFragment`] under the current transform.
    pub fn include_fragment(&mut self, fragment: Arc<SceneFragment>) {
        if fragment.is_empty() {
            return;
        }
        self.push(DrawOp::IncludeFragment {
            fragment,
            transform: self.transform,
        });
    }

    /// Consume this scene and produce an immutable [`SceneFragment`] for subtree caching.
    pub fn into_fragment(self) -> Arc<SceneFragment> {
        Arc::new(SceneFragment {
            ops: self.ops,
            paths: self.paths,
            glyphs: self.glyphs,
        })
    }

    /// Clear all recorded operations and reset builder stacks, advancing `revision`.
    pub fn clear(&mut self) {
        self.ops.clear();
        self.paths.clear();
        self.glyphs.clear();
        self.transform = Affine::IDENTITY;
        self.transform_stack.clear();
        self.layer_depth = 0;
        self.revision = self.revision.wrapping_add(1);
    }

    fn intern_path(&mut self, path: BezPath) -> PathId {
        let index = u32::try_from(self.paths.len()).unwrap_or(u32::MAX);
        self.paths.push(path);
        PathId::new(index)
    }

    fn push(&mut self, op: DrawOp) {
        self.ops.push(op);
        self.revision = self.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_rect() -> Rect {
        Rect::new(0.0, 0.0, 10.0, 10.0)
    }

    #[test]
    fn scene_and_fragment_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}

        assert_send_sync::<Scene>();
        assert_send_sync::<SceneFragment>();
        assert_send_sync::<DrawOp>();
        assert_send_sync::<ImageData>();
    }

    #[test]
    fn records_rounded_rects_and_box_shadows_without_path_allocation() {
        let mut scene = Scene::new();
        let rrect = RoundedRect::new(0.0, 0.0, 100.0, 40.0, 12.0);
        let shadow = BoxShadow::new(Vec2::new(0.0, 4.0), 12.0, Color::BLACK).with_spread(2.0);

        scene.box_shadow(rrect, shadow);
        scene.fill_rounded_rect(rrect, Color::WHITE);
        scene.stroke_rounded_rect(rrect, 2.0, Color::BLACK);

        assert_eq!(scene.len(), 3);
        assert!(matches!(
            scene.ops(),
            [
                DrawOp::BoxShadow { .. },
                DrawOp::FillRoundedRect { .. },
                DrawOp::StrokeRoundedRect { .. }
            ]
        ));
    }

    #[test]
    fn paths_and_glyph_runs_resolve_from_side_pools() {
        let mut scene = Scene::new();
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((10.0, 10.0));
        path.close_path();

        scene.fill_path(path.clone(), Color::BLACK);
        scene.stroke_path(path.clone(), Stroke::new(1.5), Color::BLACK);

        let glyphs = [
            PositionedGlyph {
                id: 10,
                x: 0.0,
                y: 12.0,
            },
            PositionedGlyph {
                id: 11,
                x: 8.5,
                y: 12.0,
            },
        ];
        scene.draw_glyph_run(FontId::new(1), 14.0, &glyphs, Color::WHITE);

        assert_eq!(scene.len(), 3);
        match &scene.ops()[0] {
            DrawOp::FillPath { path: id, .. } => assert_eq!(scene.path(*id), Some(&path)),
            other => panic!("unexpected op: {other:?}"),
        }
        match &scene.ops()[2] {
            DrawOp::DrawGlyphRun {
                font,
                glyphs: range,
                ..
            } => {
                assert_eq!(*font, FontId::new(1));
                assert_eq!(scene.glyphs(range.clone()), Some(glyphs.as_slice()));
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn layers_and_transforms_compose_and_pair_cleanly() {
        let mut scene = Scene::new();
        let translate = Affine::translate((10.0, 20.0));
        let scale = Affine::scale(2.0);

        scene.push_transform(translate);
        scene.push_layer(Layer::clip_rect(unit_rect()).with_opacity(0.5));
        scene.push_transform(scale);
        scene.fill_rect(unit_rect(), Color::BLACK);
        assert!(scene.pop_transform());
        assert_eq!(scene.layer_depth(), 1);
        assert!(scene.pop_layer());
        assert!(!scene.pop_layer());
        assert!(scene.pop_transform());
        assert!(!scene.pop_transform());

        assert!(matches!(
            scene.ops(),
            [
                DrawOp::PushLayer {
                    layer: Layer {
                        clip: ClipShape::Rect(_),
                        ..
                    },
                    transform,
                },
                DrawOp::FillRect { .. },
                DrawOp::PopLayer
            ] if *transform == translate
        ));
        match &scene.ops()[1] {
            DrawOp::FillRect { transform, .. } => assert_eq!(*transform, translate * scale),
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn fragments_can_be_included_and_reused_across_scenes() {
        let mut sub = Scene::new();
        sub.fill_rect(unit_rect(), Color::BLACK);
        let fragment = sub.into_fragment();
        assert_eq!(fragment.len(), 1);

        let mut root = Scene::new();
        root.push_transform(Affine::translate((50.0, 60.0)));
        root.include_fragment(Arc::clone(&fragment));

        assert_eq!(root.len(), 1);
        assert!(matches!(
            &root.ops()[0],
            DrawOp::IncludeFragment {
                fragment: included,
                transform,
            } if Arc::ptr_eq(included, &fragment) && *transform == Affine::translate((50.0, 60.0))
        ));
    }

    #[test]
    fn revision_advances_on_mutation_and_clear_while_eq_ignores_revision() {
        let mut a = Scene::new();
        assert_eq!(a.revision(), 0);
        a.fill_rect(unit_rect(), Color::BLACK);
        assert_eq!(a.revision(), 1);
        a.push_transform(Affine::scale(2.0));
        assert_eq!(a.revision(), 1);

        let mut b = Scene::new();
        b.clear();
        b.fill_rect(unit_rect(), Color::BLACK);
        b.push_transform(Affine::scale(2.0));

        assert_eq!(a, b);
        assert_ne!(a.revision(), b.revision());

        a.clear();
        assert!(a.is_empty());
        assert_eq!(a.layer_depth(), 0);
        assert_eq!(a.transform(), Affine::IDENTITY);
    }

    #[test]
    fn image_data_validates_pixel_buffer_dimensions() {
        assert!(ImageData::new(0, 4, vec![]).is_none());
        assert!(ImageData::new(2, 2, vec![0; 15]).is_none());
        let valid = ImageData::new(2, 2, vec![255; 16]).expect("2x2 RGBA8 needs 16 bytes");
        assert_eq!(valid.width(), 2);
        assert_eq!(valid.height(), 2);
        assert_eq!(valid.pixels().len(), 16);
    }
}
