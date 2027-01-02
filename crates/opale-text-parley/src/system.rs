//! Non-singleton [`ParleyTextSystem`] implementing [`opale_text::TextSystem`]
//! via `parley` and `fontique`.

use std::collections::HashMap;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use opale_scene::resource::{FontData, FontId, PositionedGlyph};
use opale_scene::{Affine, Point, Rect, Size};
use opale_text::{
    Affinity, FontFamily, FontStyle, FontWeight, LineHeight, LineMetrics, ShapedRun, TextAlign,
    TextHitTest, TextLayout, TextPosition, TextStyle, TextSystem,
};
use parley::fontique::{Blob, Collection, CollectionOptions, SourceCache};
use parley::{
    Affinity as ParleyAffinity, Alignment as ParleyAlignment, AlignmentOptions, BoundingBox,
    Cursor, FontContext, FontData as ParleyFontData, FontFamily as ParleyFontFamily,
    FontFamilyName as ParleyFontFamilyName, FontStyle as ParleyFontStyle,
    FontWeight as ParleyFontWeight, GenericFamily as ParleyGenericFamily, Layout, LayoutContext,
    LineHeight as ParleyLineHeight, PositionedLayoutItem, Selection, StyleProperty,
};

struct SharedFontBytes(Arc<[u8]>);

impl AsRef<[u8]> for SharedFontBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

struct ParleyHitTest {
    inner: Layout<()>,
}

impl fmt::Debug for ParleyHitTest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParleyHitTest")
            .field("lines", &self.inner.len())
            .finish()
    }
}

const fn to_parley_affinity(affinity: Affinity) -> ParleyAffinity {
    match affinity {
        Affinity::Upstream => ParleyAffinity::Upstream,
        Affinity::Downstream => ParleyAffinity::Downstream,
    }
}

const fn from_parley_affinity(affinity: ParleyAffinity) -> Affinity {
    match affinity {
        ParleyAffinity::Upstream => Affinity::Upstream,
        ParleyAffinity::Downstream => Affinity::Downstream,
    }
}

impl TextHitTest for ParleyHitTest {
    fn hit_test(&self, point: Point) -> usize {
        self.hit_test_position(point).index
    }

    fn hit_test_position(&self, point: Point) -> TextPosition {
        let cursor = Cursor::from_point(&self.inner, point.x as f32, point.y as f32);
        TextPosition::new(cursor.index(), from_parley_affinity(cursor.affinity()))
    }

    fn caret_rect(&self, byte_index: usize, caret_width: f64) -> Rect {
        self.caret_rect_at(TextPosition::downstream(byte_index), caret_width)
    }

    fn caret_rect_at(&self, pos: TextPosition, caret_width: f64) -> Rect {
        let cursor =
            Cursor::from_byte_index(&self.inner, pos.index, to_parley_affinity(pos.affinity));
        bbox_to_rect(cursor.geometry(&self.inner, caret_width as f32))
    }

    fn range_rects(&self, range: Range<usize>) -> Vec<Rect> {
        self.selection_rects(
            TextPosition::downstream(range.start),
            TextPosition::downstream(range.end),
        )
    }

    fn selection_rects(&self, anchor: TextPosition, focus: TextPosition) -> Vec<Rect> {
        let anchor_c = Cursor::from_byte_index(
            &self.inner,
            anchor.index,
            to_parley_affinity(anchor.affinity),
        );
        let focus_c =
            Cursor::from_byte_index(&self.inner, focus.index, to_parley_affinity(focus.affinity));
        let selection = Selection::new(anchor_c, focus_c);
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

fn to_parley_weight(weight: FontWeight) -> ParleyFontWeight {
    ParleyFontWeight::new(weight.value())
}

fn to_parley_style(style: FontStyle) -> ParleyFontStyle {
    match style {
        FontStyle::Normal => ParleyFontStyle::Normal,
        FontStyle::Italic => ParleyFontStyle::Italic,
        FontStyle::Oblique(angle) => ParleyFontStyle::Oblique(angle.filter(|a| a.is_finite())),
    }
}

fn to_parley_family(family: &FontFamily) -> ParleyFontFamily<'_> {
    match family {
        FontFamily::SystemUi => {
            ParleyFontFamily::Single(ParleyFontFamilyName::Generic(ParleyGenericFamily::SystemUi))
        }
        FontFamily::SansSerif => ParleyFontFamily::Single(ParleyFontFamilyName::Generic(
            ParleyGenericFamily::SansSerif,
        )),
        FontFamily::Serif => {
            ParleyFontFamily::Single(ParleyFontFamilyName::Generic(ParleyGenericFamily::Serif))
        }
        FontFamily::Monospace => ParleyFontFamily::Single(ParleyFontFamilyName::Generic(
            ParleyGenericFamily::Monospace,
        )),
        FontFamily::Named(name) => ParleyFontFamily::named(name.as_ref()),
    }
}

const fn to_parley_align(align: TextAlign) -> ParleyAlignment {
    match align {
        TextAlign::Start => ParleyAlignment::Start,
        TextAlign::Center => ParleyAlignment::Center,
        TextAlign::End => ParleyAlignment::End,
    }
}

fn to_parley_line_height(line_height: LineHeight) -> ParleyLineHeight {
    match line_height.sanitized() {
        LineHeight::Multiple(factor) => ParleyLineHeight::FontSizeRelative(factor),
        LineHeight::Px(px) => ParleyLineHeight::Absolute(px),
    }
}

/// Owned, isolated `parley`-backed text shaping and font discovery runtime.
///
/// `ParleyTextSystem` holds no global mutable state so applications and headless
/// tests can instantiate independent instances. Newly referenced font faces are
/// queued lazily and drained via [`TextSystem::drain_pending_fonts`] right before
/// submitting a frame to a renderer.
pub struct ParleyTextSystem {
    font_cx: FontContext,
    layout_cx: LayoutContext<()>,
    // 将 parley/fontique 命中的 (blob_id, face_index) 稳定映射到 Opale 的 FontId.
    font_ids: HashMap<(u64, u32), FontId>,
    next_font_id: u64,
    registered_fonts: Vec<(FontId, FontData)>,
    // registered_fonts 中已通过 drain_pending_fonts 同步给渲染器的前缀长度.
    synced_fonts: usize,
}

impl ParleyTextSystem {
    /// Create a text system with OS system font discovery enabled.
    #[cfg(feature = "system-fonts")]
    pub fn new() -> Self {
        Self::from_font_context(FontContext::new())
    }

    /// Create an isolated text system with no system font discovery.
    ///
    /// Use [`register_font_bytes`](Self::register_font_bytes) to load explicit
    /// in-memory fonts for fast, deterministic headless tests.
    pub fn empty() -> Self {
        let collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        Self::from_font_context(FontContext {
            collection,
            source_cache: SourceCache::default(),
        })
    }

    fn from_font_context(font_cx: FontContext) -> Self {
        Self {
            font_cx,
            layout_cx: LayoutContext::new(),
            font_ids: HashMap::new(),
            next_font_id: 1,
            registered_fonts: Vec::new(),
            synced_fonts: 0,
        }
    }

    /// Register raw OpenType/TrueType font bytes (`ttf`, `otf`, `ttc`, `otc`) into this text system.
    ///
    /// Returns the number of font families discovered inside `bytes`.
    pub fn register_font_bytes(&mut self, bytes: impl Into<Arc<[u8]>>) -> usize {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return 0;
        }
        let blob = Blob::new(Arc::new(SharedFontBytes(bytes)));
        self.font_cx.collection.register_fonts(blob, None).len()
    }

    fn intern_font(&mut self, font: &ParleyFontData) -> FontId {
        let blob_id = font.data.id();
        let key = (blob_id, font.index);
        if let Some(&existing) = self.font_ids.get(&key) {
            return existing;
        }

        let id = FontId::new(self.next_font_id);
        self.next_font_id = self.next_font_id.saturating_add(1);

        // 直接零拷贝共享 fontique::Blob 底层引用计数字节, 避免拷贝整份系统字体文件 (如几十 MB 的 CJK TTC).
        if let Some(font_data) = FontData::from_shared(Arc::new(font.data.clone()), font.index) {
            self.font_ids.insert(key, id);
            self.registered_fonts.push((id, font_data));
        }

        id
    }

    fn shape_layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
        retain_hit_test: bool,
    ) -> TextLayout {
        let font_size = style.sanitized_font_size();
        let fallback_line_height = style.line_height.resolve_fallback(font_size);

        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, text, 1.0, true);
        builder.push_default(StyleProperty::FontSize(font_size));
        builder.push_default(StyleProperty::FontWeight(to_parley_weight(style.weight)));
        builder.push_default(StyleProperty::FontStyle(to_parley_style(style.style)));
        builder.push_default(StyleProperty::FontFamily(to_parley_family(&style.family)));
        builder.push_default(StyleProperty::LineHeight(to_parley_line_height(
            style.line_height,
        )));
        if style.letter_spacing.is_finite() && style.letter_spacing != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(style.letter_spacing));
        }

        let mut layout: Layout<()> = builder.build(text);
        let bounded_width = max_width.filter(|w| w.is_finite() && *w >= 0.0);

        match bounded_width {
            Some(width) => {
                layout.set_alignment(to_parley_align(style.align), AlignmentOptions::default());
                layout.break_all_lines(Some(width));
            }
            None => {
                // 无界宽度时先按自然行宽断行; 若存在显式多行且要求居中/右对齐, 以自然行宽向上 1 ULP 对齐避免浮点舍入误折行.
                layout.break_all_lines(None);
                if style.align != TextAlign::Start && layout.len() > 1 {
                    let natural_width = layout.width().next_up();
                    layout.set_alignment(to_parley_align(style.align), AlignmentOptions::default());
                    layout.break_all_lines(Some(natural_width));
                }
            }
        }

        let mut lines = Vec::with_capacity(layout.len());
        let mut runs = Vec::new();

        for line in layout.lines() {
            let metrics = line.metrics();
            lines.push(LineMetrics {
                baseline: metrics.baseline,
                min_coord: metrics.block_min_coord,
                max_coord: metrics.block_max_coord,
                advance: metrics.advance,
                text_range: line.text_range(),
            });

            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let glyphs: Vec<PositionedGlyph> = glyph_run
                    .positioned_glyphs()
                    .map(|g| PositionedGlyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    })
                    .collect();
                if glyphs.is_empty() {
                    continue;
                }

                let run = glyph_run.run();
                let font_id = self.intern_font(run.font());
                let glyph_transform = run
                    .synthesis()
                    .skew()
                    .map(|angle| Affine::skew(f64::from(angle.to_radians().tan()), 0.0));

                runs.push(ShapedRun {
                    font: font_id,
                    font_size: run.font_size(),
                    glyphs,
                    normalized_coords: run
                        .normalized_coords()
                        .iter()
                        .map(|coord| coord.to_bits())
                        .collect(),
                    glyph_transform,
                });
            }
        }

        let size = Size::new(f64::from(layout.width()), f64::from(layout.height()));
        let hit_test: Option<Arc<dyn TextHitTest>> =
            retain_hit_test.then(|| Arc::new(ParleyHitTest { inner: layout }) as _);
        TextLayout::new(
            text.len(),
            runs,
            lines,
            size,
            fallback_line_height,
            hit_test,
        )
    }
}

impl TextSystem for ParleyTextSystem {
    fn register_font_bytes(&mut self, bytes: Arc<[u8]>) -> usize {
        ParleyTextSystem::register_font_bytes(self, bytes)
    }

    fn layout(&mut self, text: &str, style: &TextStyle, max_width: Option<f32>) -> TextLayout {
        self.shape_layout(text, style, max_width, true)
    }

    fn layout_display(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
    ) -> TextLayout {
        // 静态展示文本提取完字形与行度量后即刻释放 parley::Layout, 降低常驻内存占用.
        self.shape_layout(text, style, max_width, false)
    }

    fn drain_pending_fonts(&mut self) -> Vec<(FontId, FontData)> {
        let start = self.synced_fonts;
        self.synced_fonts = self.registered_fonts.len();
        self.registered_fonts[start..].to_vec()
    }

    fn registered_fonts(&self) -> &[(FontId, FontData)] {
        &self.registered_fonts
    }

    fn has_pending_fonts(&self) -> bool {
        self.synced_fonts < self.registered_fonts.len()
    }

    fn font_count(&self) -> usize {
        self.font_ids.len()
    }
}

impl fmt::Debug for ParleyTextSystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParleyTextSystem")
            .field("font_count", &self.font_ids.len())
            .field(
                "pending_fonts",
                &(self.registered_fonts.len() - self.synced_fonts),
            )
            .finish()
    }
}

impl Default for ParleyTextSystem {
    fn default() -> Self {
        #[cfg(feature = "system-fonts")]
        {
            Self::new()
        }
        #[cfg(not(feature = "system-fonts"))]
        {
            Self::empty()
        }
    }
}
