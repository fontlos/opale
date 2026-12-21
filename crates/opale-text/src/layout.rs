//! Cached shaped text layout, `Scene` glyph painting, and caret/selection hit-testing.

use std::fmt;
use std::ops::Range;

use opale_scene::resource::{FontId, GlyphRunOptions, PositionedGlyph};
use opale_scene::{Affine, Brush, Point, Rect, Scene, Size};
use parley::{Affinity, BoundingBox, Cursor, Layout, Selection};

/// A pre-shaped run of positioned glyphs sharing one font face and size.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedRun {
    /// Registered font identifier resolved by [`TextSystem`](crate::TextSystem).
    pub font: FontId,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Positioned glyphs relative to the layout origin `(0, 0)`.
    pub glyphs: Vec<PositionedGlyph>,
    /// Normalized variable-font axis coordinates in F2Dot14 units.
    pub normalized_coords: Vec<i16>,
    /// Optional per-glyph transform (such as synthetic oblique skew).
    pub glyph_transform: Option<Affine>,
    /// Line baseline Y coordinate in logical pixels.
    pub baseline: f32,
    /// Run start X coordinate in logical pixels.
    pub offset: f32,
    /// Horizontal advance of this run in logical pixels.
    pub advance: f32,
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

/// Cached text shaping and line-breaking result produced by [`TextSystem`](crate::TextSystem).
///
/// Paint color is supplied at [`paint`](Self::paint) time so pure color updates
/// never re-shape or re-break lines. Caret and hit-testing queries delegate to
/// the underlying Unicode cluster layout while hiding `parley` internals.
#[derive(Clone)]
pub struct TextLayout {
    inner: Layout<()>,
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
    pub(crate) fn new(
        inner: Layout<()>,
        text_len: usize,
        runs: Vec<ShapedRun>,
        lines: Vec<LineMetrics>,
        size: Size,
        fallback_line_height: f32,
    ) -> Self {
        Self {
            inner,
            text_len,
            runs,
            lines,
            size,
            fallback_line_height,
        }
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
        if self.text_len == 0 {
            return 0;
        }
        let cursor = Cursor::from_point(&self.inner, point.x as f32, point.y as f32);
        cursor.index().min(self.text_len)
    }

    /// Compute the logical caret rectangle for `byte_index` with stroke width `caret_width`.
    ///
    /// Out-of-bounds indices are safely clamped to `text_len`. For empty layouts,
    /// returns a caret at `(0, 0)` spanning [`fallback_line_height`](Self::fallback_line_height).
    pub fn caret_rect(&self, byte_index: usize, caret_width: f64) -> Rect {
        let width = if caret_width.is_finite() {
            caret_width.max(1.0)
        } else {
            1.5
        };

        if self.text_len == 0 || self.lines.is_empty() {
            return Rect::new(0.0, 0.0, width, f64::from(self.fallback_line_height));
        }

        let clamped = byte_index.min(self.text_len);
        let cursor = Cursor::from_byte_index(&self.inner, clamped, Affinity::Downstream);
        let bbox = cursor.geometry(&self.inner, width as f32);
        let rect = bbox_to_rect(bbox);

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

        let anchor = Cursor::from_byte_index(&self.inner, start, Affinity::Downstream);
        let focus = Cursor::from_byte_index(&self.inner, end, Affinity::Downstream);
        let selection = Selection::new(anchor, focus);
        selection
            .geometry(&self.inner)
            .into_iter()
            .map(|(bbox, _line)| bbox_to_rect(bbox))
            .collect()
    }
}

fn bbox_to_rect(bbox: BoundingBox) -> Rect {
    Rect::new(bbox.x0, bbox.y0, bbox.x1, bbox.y1)
}
