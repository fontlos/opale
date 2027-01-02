//! Cached shaped text layout, `Scene` glyph painting, and backend-pluggable hit-testing.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use opale_scene::resource::{FontId, GlyphRunOptions, PositionedGlyph};
use opale_scene::{Affine, Brush, Point, Rect, Scene, Size};

/// A pre-shaped run of positioned glyphs sharing one font face and size.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedRun {
    /// Registered font identifier resolved by a [`TextSystem`](crate::TextSystem).
    pub font: FontId,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Positioned glyphs relative to the layout origin `(0, 0)`.
    pub glyphs: Vec<PositionedGlyph>,
    /// Normalized variable-font axis coordinates in F2Dot14 units.
    pub normalized_coords: Vec<i16>,
    /// Optional per-glyph transform (such as synthetic oblique skew).
    pub glyph_transform: Option<Affine>,
}

/// Metrics for a single laid-out line inside a [`TextLayout`].
#[derive(Clone, Debug, PartialEq)]
pub struct LineMetrics {
    /// Baseline Y coordinate relative to the layout top edge.
    pub baseline: f32,
    /// Top Y coordinate of the line box.
    pub min_coord: f32,
    /// Bottom Y coordinate of the line box.
    pub max_coord: f32,
    /// Horizontal advance of the line in logical pixels.
    pub advance: f32,
    /// UTF-8 byte range in the source string covered by this line.
    pub text_range: Range<usize>,
}

impl LineMetrics {
    /// Height of this line box in logical pixels.
    pub fn height(&self) -> f32 {
        (self.max_coord - self.min_coord).max(0.0)
    }
}

/// Visual side of a soft line-wrap boundary to which a caret belongs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Affinity {
    /// Caret binds to the trailing edge of the preceding character (end of wrapped line).
    Upstream,
    /// Caret binds to the leading edge of the following character (start of next wrapped line).
    #[default]
    Downstream,
}

/// Caret or selection endpoint in UTF-8 byte coordinates plus wrap-boundary [`Affinity`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextPosition {
    /// Valid UTF-8 byte offset in the source string (`0..=text.len()`).
    pub index: usize,
    /// Visual affinity at soft-wrapped line breaks.
    pub affinity: Affinity,
}

impl TextPosition {
    /// Create a [`TextPosition`] with explicit byte offset and [`Affinity`].
    pub const fn new(index: usize, affinity: Affinity) -> Self {
        Self { index, affinity }
    }

    /// Create a [`TextPosition`] with [`Affinity::Downstream`].
    pub const fn downstream(index: usize) -> Self {
        Self {
            index,
            affinity: Affinity::Downstream,
        }
    }

    /// Create a [`TextPosition`] with [`Affinity::Upstream`].
    pub const fn upstream(index: usize) -> Self {
        Self {
            index,
            affinity: Affinity::Upstream,
        }
    }
}

/// Backend-specific hit-testing, caret geometry, and selection range queries
/// attached to a [`TextLayout`].
pub trait TextHitTest: fmt::Debug + Send + Sync {
    /// Map a layout-local logical point to the nearest valid UTF-8 cluster byte offset.
    fn hit_test(&self, point: Point) -> usize;

    /// Map a layout-local logical point to the nearest [`TextPosition`] (byte offset + [`Affinity`]).
    fn hit_test_position(&self, point: Point) -> TextPosition {
        TextPosition::downstream(self.hit_test(point))
    }

    /// Compute the logical caret rectangle for `byte_index` with stroke width `caret_width`.
    fn caret_rect(&self, byte_index: usize, caret_width: f64) -> Rect;

    /// Compute the logical caret rectangle for `pos` (honoring wrap-boundary [`Affinity`]).
    fn caret_rect_at(&self, pos: TextPosition, caret_width: f64) -> Rect {
        self.caret_rect(pos.index, caret_width)
    }

    /// Compute highlight rectangles covering `range` (UTF-8 byte offsets).
    fn range_rects(&self, range: Range<usize>) -> Vec<Rect>;

    /// Compute highlight rectangles covering the selection between `anchor` and `focus`.
    fn selection_rects(&self, anchor: TextPosition, focus: TextPosition) -> Vec<Rect> {
        let start = anchor.index.min(focus.index);
        let end = anchor.index.max(focus.index);
        self.range_rects(start..end)
    }
}

/// Cached text shaping and line-breaking result produced by a [`TextSystem`](crate::TextSystem).
///
/// Paint color is supplied at [`paint`](Self::paint) time so pure color updates
/// never re-shape or re-break lines. Interactive caret and selection queries
/// delegate to an optional backend-provided [`TextHitTest`] implementation.
#[derive(Clone)]
pub struct TextLayout {
    hit_test: Option<Arc<dyn TextHitTest>>,
    text_len: usize,
    runs: Vec<ShapedRun>,
    lines: Vec<LineMetrics>,
    size: Size,
    fallback_line_height: f32,
}

impl fmt::Debug for TextLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextLayout")
            .field("size", &self.size)
            .field("text_len", &self.text_len)
            .field("lines", &self.lines.len())
            .field("runs", &self.runs.len())
            .finish()
    }
}

impl TextLayout {
    /// Construct a [`TextLayout`] from backend-produced shaped runs, line metrics,
    /// bounding size, fallback line height, and optional [`TextHitTest`] handle.
    pub fn new(
        text_len: usize,
        runs: Vec<ShapedRun>,
        lines: Vec<LineMetrics>,
        size: Size,
        fallback_line_height: f32,
        hit_test: Option<Arc<dyn TextHitTest>>,
    ) -> Self {
        let fallback_line_height = if fallback_line_height.is_finite() {
            fallback_line_height.max(1.0)
        } else {
            16.0
        };
        Self {
            hit_test,
            text_len,
            runs,
            lines,
            size,
            fallback_line_height,
        }
    }

    /// Construct an empty [`TextLayout`] carrying only a fallback single-line height.
    pub fn empty(fallback_line_height: f32) -> Self {
        Self::new(
            0,
            Vec::new(),
            Vec::new(),
            Size::ZERO,
            fallback_line_height,
            None,
        )
    }

    /// Logical bounding box size of the laid-out text.
    pub const fn size(&self) -> Size {
        self.size
    }

    /// Logical width of the laid-out text.
    pub const fn width(&self) -> f64 {
        self.size.width
    }

    /// Logical height of the laid-out text.
    pub const fn height(&self) -> f64 {
        self.size.height
    }

    /// Byte length of the source text used to build this layout.
    pub const fn text_len(&self) -> usize {
        self.text_len
    }

    /// Fallback single-line height in logical pixels (useful when laying out empty text inputs).
    pub const fn fallback_line_height(&self) -> f64 {
        self.fallback_line_height as f64
    }

    /// Number of laid-out lines.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Per-line metrics in visual top-to-bottom order.
    pub fn lines(&self) -> &[LineMetrics] {
        &self.lines
    }

    /// Pre-shaped glyph runs ready for [`Scene`] recording.
    pub fn runs(&self) -> &[ShapedRun] {
        &self.runs
    }

    /// Whether this layout contains no shaped glyph runs.
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// Whether this layout retains backend hit-testing and caret geometry metadata.
    ///
    /// Interactive text inputs retain hit-test metadata via [`TextSystem::layout`](crate::TextSystem::layout),
    /// whereas display-only text shaped via [`TextSystem::layout_display`](crate::TextSystem::layout_display)
    /// may drop it to save retained memory.
    pub fn has_hit_test(&self) -> bool {
        self.hit_test.is_some()
    }

    /// Record all shaped glyph runs into `scene` at `origin` using `brush`.
    pub fn paint(&self, scene: &mut Scene, origin: Point, brush: impl Into<Brush>) {
        if self.runs.is_empty() {
            return;
        }
        let brush = brush.into();
        let translated = origin != Point::ZERO;
        if translated {
            scene.push_transform(Affine::translate((origin.x, origin.y)));
        }

        for run in &self.runs {
            let mut options = GlyphRunOptions::new().with_normalized_coords(&run.normalized_coords);
            if let Some(transform) = run.glyph_transform {
                options = options.with_glyph_transform(transform);
            }
            scene.draw_glyph_run_with(run.font, run.font_size, &run.glyphs, brush.clone(), options);
        }

        if translated {
            scene.pop_transform();
        }
    }

    /// Map a point in layout-local logical coordinates to the nearest UTF-8 cluster byte offset.
    pub fn hit_test(&self, point: Point) -> usize {
        self.hit_test_position(point).index
    }

    /// Map a point in layout-local logical coordinates to the nearest [`TextPosition`].
    pub fn hit_test_position(&self, point: Point) -> TextPosition {
        if self.text_len == 0 {
            return TextPosition::downstream(0);
        }
        self.hit_test
            .as_deref()
            .map_or(TextPosition::downstream(0), |ht| {
                let pos = ht.hit_test_position(point);
                TextPosition::new(pos.index.min(self.text_len), pos.affinity)
            })
    }

    /// Compute the logical caret rectangle for `byte_index` with stroke width `caret_width`.
    ///
    /// Out-of-bounds indices are safely clamped to `text_len`. For empty layouts,
    /// returns a caret at `(0, 0)` spanning [`fallback_line_height`](Self::fallback_line_height).
    pub fn caret_rect(&self, byte_index: usize, caret_width: f64) -> Rect {
        self.caret_rect_at(TextPosition::downstream(byte_index), caret_width)
    }

    /// Compute the logical caret rectangle for `pos` with stroke width `caret_width`,
    /// preserving soft-wrap line boundary [`Affinity`].
    pub fn caret_rect_at(&self, pos: TextPosition, caret_width: f64) -> Rect {
        let width = if caret_width.is_finite() {
            caret_width.max(1.0)
        } else {
            1.5
        };

        if self.text_len == 0 || self.lines.is_empty() {
            return Rect::new(0.0, 0.0, width, f64::from(self.fallback_line_height));
        }

        let clamped = TextPosition::new(pos.index.min(self.text_len), pos.affinity);
        let Some(ht) = self.hit_test.as_deref() else {
            return Rect::new(0.0, 0.0, width, f64::from(self.fallback_line_height));
        };
        let rect = ht.caret_rect_at(clamped, width);

        // 若空行或退化度量导致高度为 0, 使用回退行高保证光标可见.
        if rect.height() <= 0.0 {
            Rect::new(
                rect.x0,
                rect.y0,
                rect.x0 + width,
                rect.y0 + f64::from(self.fallback_line_height),
            )
        } else {
            rect
        }
    }

    /// Compute highlight rectangles covering `range` (UTF-8 byte offsets), useful for
    /// IME preedit underlines and text selection.
    pub fn range_rects(&self, range: Range<usize>) -> Vec<Rect> {
        let start = range.start.min(self.text_len);
        let end = range.end.min(self.text_len);
        if start >= end || self.text_len == 0 {
            return Vec::new();
        }
        self.hit_test
            .as_deref()
            .map_or_else(Vec::new, |ht| ht.range_rects(start..end))
    }

    /// Compute highlight rectangles covering the selection between `anchor` and `focus`.
    pub fn selection_rects(&self, anchor: TextPosition, focus: TextPosition) -> Vec<Rect> {
        let a = TextPosition::new(anchor.index.min(self.text_len), anchor.affinity);
        let b = TextPosition::new(focus.index.min(self.text_len), focus.affinity);
        if a.index == b.index || self.text_len == 0 {
            return Vec::new();
        }
        self.hit_test
            .as_deref()
            .map_or_else(Vec::new, |ht| ht.selection_rects(a, b))
    }

    /// Resolve the 0-based visual line index containing `pos`.
    pub fn line_index_for(&self, pos: TextPosition) -> usize {
        if self.lines.is_empty() {
            return 0;
        }
        let caret = self.caret_rect_at(pos, 1.0);
        let mid_y = ((caret.y0 + caret.y1) * 0.5) as f32;
        for (idx, line) in self.lines.iter().enumerate() {
            if mid_y >= line.min_coord && mid_y <= line.max_coord {
                return idx;
            }
        }
        if mid_y < self.lines[0].min_coord {
            0
        } else {
            self.lines.len() - 1
        }
    }

    /// Return the start [`TextPosition`] of the visual line containing `pos`.
    pub fn line_start(&self, pos: TextPosition) -> TextPosition {
        if self.lines.is_empty() {
            return TextPosition::downstream(0);
        }
        let idx = self.line_index_for(pos);
        TextPosition::downstream(self.lines[idx].text_range.start.min(self.text_len))
    }

    /// Return the end [`TextPosition`] of the visual line containing `pos`.
    ///
    /// Hard line breaks (`\n` / `\r\n`) stop before the newline character; soft-wrapped
    /// lines return [`Affinity::Upstream`] so the caret stays at the end of that line.
    pub fn line_end(&self, text: &str, pos: TextPosition) -> TextPosition {
        if self.lines.is_empty() {
            return TextPosition::downstream(self.text_len);
        }
        let idx = self.line_index_for(pos);
        let range = &self.lines[idx].text_range;
        let end = range.end.min(text.len());
        let start = range.start.min(end);
        let slice = &text[start..end];
        if let Some(stripped) = slice.strip_suffix("\r\n") {
            TextPosition::downstream(start + stripped.len())
        } else if let Some(stripped) = slice.strip_suffix('\n') {
            TextPosition::downstream(start + stripped.len())
        } else if idx + 1 < self.lines.len() {
            // 软换行行尾使用 Upstream, 避免光标视觉跳到下一行行首.
            TextPosition::upstream(end)
        } else {
            TextPosition::downstream(end)
        }
    }

    /// Move `pos` vertically by `line_delta` visual lines while preserving `preferred_x`.
    pub fn move_vertical(
        &self,
        pos: TextPosition,
        line_delta: isize,
        preferred_x: f64,
    ) -> TextPosition {
        if self.lines.is_empty() || line_delta == 0 {
            return pos;
        }
        let current = self.line_index_for(pos) as isize;
        let max_idx = (self.lines.len() - 1) as isize;
        let target = (current + line_delta).clamp(0, max_idx) as usize;
        if target == current as usize {
            return pos;
        }
        let line = &self.lines[target];
        let mid_y = f64::from((line.min_coord + line.max_coord) * 0.5);
        self.hit_test_position(Point::new(preferred_x, mid_y))
    }
}
