//! Non-singleton [`TextSystem`] managing `parley` contexts and lazy font upload tracking.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use opale_scene::resource::{FontData, FontId, PositionedGlyph};
use opale_scene::{Affine, Size};
use parley::fontique::{Blob, Collection, CollectionOptions, SourceCache};
use parley::{
    AlignmentOptions, FontContext, FontData as ParleyFontData, Layout, LayoutContext,
    PositionedLayoutItem, StyleProperty,
};

use crate::{LineMetrics, ShapedRun, TextAlign, TextLayout, TextStyle};

struct SharedFontBytes(Arc<[u8]>);

impl AsRef<[u8]> for SharedFontBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// Owned, isolated text shaping and font discovery runtime.
///
/// `TextSystem` holds no global mutable state so applications and headless tests
/// can instantiate independent instances. Newly referenced font faces are queued
/// lazily and drained via [`drain_pending_fonts`](Self::drain_pending_fonts) right
/// before submitting a frame to a renderer.
pub struct TextSystem {
    font_cx: FontContext,
    layout_cx: LayoutContext<()>,
    // 将 parley/fontique 命中的 (blob_id, face_index) 稳定映射到 Opale 的 FontId.
    font_ids: HashMap<(u64, u32), FontId>,
    // 按 blob_id 缓存共享字节, 避免多 face TTC 系统字体整文件重复拷贝.
    font_blobs: HashMap<u64, Arc<[u8]>>,
    next_font_id: u64,
    registered_fonts: Vec<(FontId, FontData)>,
    // registered_fonts 中已通过 drain_pending_fonts 同步给渲染器的前缀长度.
    synced_fonts: usize,
}

impl TextSystem {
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
            font_blobs: HashMap::new(),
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
        let blob = Blob::new(Arc::new(SharedFontBytes(Arc::clone(&bytes))));
        let blob_id = blob.id();
        let registered = self.font_cx.collection.register_fonts(blob, None);
        if !registered.is_empty() {
            // 缓存调用方传入的 Arc<[u8]>, intern_font 命中该 blob_id 时直接零拷贝复用.
            self.font_blobs.insert(blob_id, bytes);
        }
        registered.len()
    }

    /// Shape, break lines, and align `text` under `style` and optional `max_width` (logical pixels).
    ///
    /// Shaping always executes at logical scale (`1.0`); render backends apply
    /// physical DPI scaling uniformly via `Frame::scale_factor`.
    pub fn layout(&mut self, text: &str, style: &TextStyle, max_width: Option<f32>) -> TextLayout {
        let font_size = if style.font_size.is_finite() {
            style.font_size.max(1.0)
        } else {
            14.0
        };
        let fallback_line_height = style.line_height.resolve_fallback(font_size);

        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, text, 1.0, true);
        builder.push_default(StyleProperty::FontSize(font_size));
        builder.push_default(StyleProperty::FontWeight(style.weight.to_parley()));
        builder.push_default(StyleProperty::FontStyle(style.style.to_parley()));
        builder.push_default(StyleProperty::FontFamily(style.family.to_parley()));
        builder.push_default(StyleProperty::LineHeight(style.line_height.to_parley()));
        if style.letter_spacing.is_finite() && style.letter_spacing != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(style.letter_spacing));
        }

        let mut layout: Layout<()> = builder.build(text);
        let bounded_width = max_width.filter(|w| w.is_finite() && *w >= 0.0);

        match bounded_width {
            Some(width) => {
                layout.set_alignment(style.align.to_parley(), AlignmentOptions::default());
                layout.break_all_lines(Some(width));
            }
            None => {
                // 无界宽度时先按自然行宽断行; 若存在显式多行且要求居中/右对齐, 再按自然最大行宽对齐,
                // 避免对齐到 f32::MAX.
                layout.break_all_lines(None);
                if style.align != TextAlign::Start && layout.len() > 1 {
                    let natural_width = layout.width();
                    layout.set_alignment(style.align.to_parley(), AlignmentOptions::default());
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
                    baseline: glyph_run.baseline(),
                    offset: glyph_run.offset(),
                    advance: glyph_run.advance(),
                });
            }
        }

        let size = Size::new(f64::from(layout.width()), f64::from(layout.height()));
        TextLayout::new(layout, text.len(), runs, lines, size, fallback_line_height)
    }

    /// Drain font resources newly discovered during layout that need uploading to a renderer.
    pub fn drain_pending_fonts(&mut self) -> Vec<(FontId, FontData)> {
        let start = self.synced_fonts;
        self.synced_fonts = self.registered_fonts.len();
        self.registered_fonts[start..].to_vec()
    }

    /// Return all font faces assigned a [`FontId`] so far, in assignment order.
    ///
    /// Useful for re-uploading fonts when a renderer is recreated (for example after
    /// `Suspended -> Resumed`) or shared with a secondary offscreen renderer.
    pub fn registered_fonts(&self) -> &[(FontId, FontData)] {
        &self.registered_fonts
    }

    /// Whether there are newly used font faces awaiting renderer upload.
    pub fn has_pending_fonts(&self) -> bool {
        self.synced_fonts < self.registered_fonts.len()
    }

    /// Number of unique font faces that have been assigned a [`FontId`] so far.
    pub fn font_count(&self) -> usize {
        self.font_ids.len()
    }

    fn intern_font(&mut self, font: &ParleyFontData) -> FontId {
        let blob_id = font.data.id();
        let key = (blob_id, font.index);
        if let Some(&existing) = self.font_ids.get(&key) {
            return existing;
        }

        let id = FontId::new(self.next_font_id);
        self.next_font_id = self.next_font_id.saturating_add(1);
        self.font_ids.insert(key, id);

        let bytes = Arc::clone(
            self.font_blobs
                .entry(blob_id)
                .or_insert_with(|| Arc::from(font.data.as_ref())),
        );
        if let Some(font_data) = FontData::new(bytes, font.index) {
            self.registered_fonts.push((id, font_data));
        }

        id
    }
}

impl fmt::Debug for TextSystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextSystem")
            .field("font_count", &self.font_ids.len())
            .field("cached_blobs", &self.font_blobs.len())
            .field(
                "pending_fonts",
                &(self.registered_fonts.len() - self.synced_fonts),
            )
            .finish()
    }
}

impl Default for TextSystem {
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
