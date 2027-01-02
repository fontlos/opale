//! Mutable [`Scene`] builder and immutable [`SceneFragment`] display list containers.

use std::ops::Range;
use std::sync::Arc;

use kurbo::{Affine, BezPath, Rect, RoundedRect, Stroke};
use peniko::{Brush, Fill, ImageQuality};

use crate::resource::{FontId, GlyphRunOptions, ImageId, PathId, PositionedGlyph};
use crate::{BoxShadow, ClipShape, DrawOp, Layer};

/// An immutable, thread-safe display list fragment cached for subtree paint reuse.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneFragment {
    ops: Vec<DrawOp>,
    paths: Vec<BezPath>,
    glyphs: Vec<PositionedGlyph>,
    normalized_coords: Vec<i16>,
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

    /// Look up normalized variable-font coordinates referenced by [`DrawOp::DrawGlyphRun`].
    pub fn normalized_coords(&self, range: Range<u32>) -> Option<&[i16]> {
        self.normalized_coords
            .get(range.start as usize..range.end as usize)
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
    // 复用于 SceneFragment 的底层缓冲池, 让后端统一按 &SceneFragment 重放而无需桥接 trait.
    data: SceneFragment,
    // revision 仅在内容变更 (含 clear) 时单调递增, 用于后端缓存键.
    revision: u64,
    transform: Affine,
    transform_stack: Vec<Affine>,
    layer_depth: usize,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            data: SceneFragment::default(),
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
        self.data == other.data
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

    /// Borrow the recorded display-list buffers as a [`SceneFragment`].
    pub const fn as_fragment(&self) -> &SceneFragment {
        &self.data
    }

    /// Recorded drawing operations in replay order.
    pub fn ops(&self) -> &[DrawOp] {
        self.data.ops()
    }

    /// Look up a path stored in this scene's path pool.
    pub fn path(&self, id: PathId) -> Option<&BezPath> {
        self.data.path(id)
    }

    /// Look up a glyph slice stored in this scene's glyph pool.
    pub fn glyphs(&self, range: Range<u32>) -> Option<&[PositionedGlyph]> {
        self.data.glyphs(range)
    }

    /// Look up normalized variable-font coordinates stored in this scene's pool.
    pub fn normalized_coords(&self, range: Range<u32>) -> Option<&[i16]> {
        self.data.normalized_coords(range)
    }

    /// Number of recorded drawing operations.
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Whether the scene has no operations.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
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
        let stroke_width = if stroke_width.is_finite() {
            stroke_width.max(0.0)
        } else {
            0.0
        };
        self.push(DrawOp::StrokeRoundedRect {
            rrect,
            stroke_width,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Record a box shadow around `rrect`.
    pub fn box_shadow(&mut self, rrect: RoundedRect, mut shadow: BoxShadow) {
        shadow.blur_radius = if shadow.blur_radius.is_finite() {
            shadow.blur_radius.max(0.0)
        } else {
            0.0
        };
        if !shadow.spread_radius.is_finite() {
            shadow.spread_radius = 0.0;
        }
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

    /// Record drawing an uploaded image resource into `rect` with [`ImageQuality::Medium`] filtering.
    pub fn draw_image(&mut self, image: ImageId, rect: Rect, opacity: f32) {
        self.draw_image_with(image, rect, opacity, ImageQuality::Medium);
    }

    /// Record drawing an uploaded image resource into `rect` with explicit sampling [`ImageQuality`].
    pub fn draw_image_with(
        &mut self,
        image: ImageId,
        rect: Rect,
        opacity: f32,
        quality: ImageQuality,
    ) {
        let opacity = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.push(DrawOp::DrawImage {
            image,
            rect,
            opacity,
            quality,
            transform: self.transform,
        });
    }

    /// Record a positioned glyph run with default [`GlyphRunOptions`].
    pub fn draw_glyph_run(
        &mut self,
        font: FontId,
        font_size: f32,
        glyphs: &[PositionedGlyph],
        brush: impl Into<Brush>,
    ) {
        self.draw_glyph_run_with(font, font_size, glyphs, brush, GlyphRunOptions::default());
    }

    /// Record a positioned glyph run with explicit variable-font and rasterization options.
    pub fn draw_glyph_run_with(
        &mut self,
        font: FontId,
        font_size: f32,
        glyphs: &[PositionedGlyph],
        brush: impl Into<Brush>,
        options: GlyphRunOptions<'_>,
    ) {
        if glyphs.is_empty() {
            return;
        }
        let start = u32::try_from(self.data.glyphs.len()).unwrap_or(u32::MAX);
        self.data.glyphs.extend_from_slice(glyphs);
        let end = u32::try_from(self.data.glyphs.len()).unwrap_or(u32::MAX);

        let normalized_coords = if options.normalized_coords.is_empty() {
            0..0
        } else {
            let coords_start = u32::try_from(self.data.normalized_coords.len()).unwrap_or(u32::MAX);
            self.data
                .normalized_coords
                .extend_from_slice(options.normalized_coords);
            let coords_end = u32::try_from(self.data.normalized_coords.len()).unwrap_or(u32::MAX);
            coords_start..coords_end
        };

        let font_size = if font_size.is_finite() {
            font_size.max(0.0)
        } else {
            0.0
        };

        self.push(DrawOp::DrawGlyphRun {
            font,
            font_size,
            glyphs: start..end,
            normalized_coords,
            glyph_transform: options.glyph_transform,
            hint: options.hint,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Push a compositing layer (`clip`, `opacity`, `blend_mode`).
    pub fn push_layer(&mut self, mut layer: Layer) {
        layer.opacity = if layer.opacity.is_finite() {
            layer.opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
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
    ///
    /// Automatically closes any remaining open layers so cached fragments are always balanced.
    pub fn into_fragment(mut self) -> Arc<SceneFragment> {
        while self.layer_depth > 0 {
            self.pop_layer();
        }
        Arc::new(self.data)
    }

    /// Clear all recorded operations and reset builder stacks, advancing `revision`.
    pub fn clear(&mut self) {
        self.data.ops.clear();
        self.data.paths.clear();
        self.data.glyphs.clear();
        self.data.normalized_coords.clear();
        self.transform = Affine::IDENTITY;
        self.transform_stack.clear();
        self.layer_depth = 0;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Shrink internal display-list and stack buffers to fit their current length.
    pub fn shrink_to_fit(&mut self) {
        self.data.ops.shrink_to_fit();
        self.data.paths.shrink_to_fit();
        self.data.glyphs.shrink_to_fit();
        self.data.normalized_coords.shrink_to_fit();
        self.transform_stack.shrink_to_fit();
    }

    /// Release excess capacity from internal buffers that grew far beyond their current length.
    pub fn trim_excess(&mut self) {
        fn trim_vec<T>(buf: &mut Vec<T>) {
            let threshold = buf.len().saturating_mul(2).max(64);
            if buf.capacity() > threshold {
                buf.shrink_to(buf.len());
            }
        }
        trim_vec(&mut self.data.ops);
        trim_vec(&mut self.data.paths);
        trim_vec(&mut self.data.glyphs);
        trim_vec(&mut self.data.normalized_coords);
        trim_vec(&mut self.transform_stack);
    }

    fn intern_path(&mut self, path: BezPath) -> PathId {
        let index = u32::try_from(self.data.paths.len()).unwrap_or(u32::MAX);
        self.data.paths.push(path);
        PathId::new(index)
    }

    fn push(&mut self, op: DrawOp) {
        self.data.ops.push(op);
        self.revision = self.revision.wrapping_add(1);
    }
}
