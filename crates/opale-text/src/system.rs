//! Object-safe [`TextSystem`] contract and headless [`NoopTextSystem`] implementation.

use std::fmt;
use std::sync::Arc;

use opale_scene::resource::{FontData, FontId};

use crate::{TextLayout, TextStyle};

/// Object-safe text shaping, font discovery, and lazy font-upload contract.
///
/// Implementations hold isolated font and layout caches with no global mutable
/// singletons. Newly referenced font faces are queued lazily and drained via
/// [`drain_pending_fonts`](Self::drain_pending_fonts) right before submitting a
/// frame to a renderer.
pub trait TextSystem: fmt::Debug {
    /// Register raw OpenType/TrueType font bytes (`ttf`, `otf`, `ttc`, `otc`).
    ///
    /// Returns the number of font families discovered inside `bytes`.
    fn register_font_bytes(&mut self, bytes: Arc<[u8]>) -> usize;

    /// Shape, break lines, and align `text` under `style` and optional `max_width` (logical pixels).
    ///
    /// Shaping always executes at logical scale (`1.0`); render backends apply
    /// physical DPI scaling uniformly via `Frame::scale_factor`.
    fn layout(&mut self, text: &str, style: &TextStyle, max_width: Option<f32>) -> TextLayout;

    /// Shape, break lines, and align `text` for non-interactive display (such as static labels).
    ///
    /// Unlike [`layout`](Self::layout), implementations may drop backend hit-testing and
    /// caret metadata after extracting glyph runs and line metrics, reducing retained memory
    /// for read-only text. Defaults to forwarding to [`layout`](Self::layout).
    fn layout_display(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
    ) -> TextLayout {
        self.layout(text, style, max_width)
    }

    /// Drain font resources newly discovered during layout that need uploading to a renderer.
    fn drain_pending_fonts(&mut self) -> Vec<(FontId, FontData)>;

    /// Return all font faces assigned a [`FontId`] so far, in assignment order.
    ///
    /// Useful for re-uploading fonts when a renderer is recreated (for example after
    /// `Suspended -> Resumed`) or shared with a secondary offscreen renderer.
    fn registered_fonts(&self) -> &[(FontId, FontData)];

    /// Whether there are newly used font faces awaiting renderer upload.
    fn has_pending_fonts(&self) -> bool;

    /// Number of unique font faces that have been assigned a [`FontId`] so far.
    fn font_count(&self) -> usize;
}

impl<T: TextSystem + ?Sized> TextSystem for Box<T> {
    fn register_font_bytes(&mut self, bytes: Arc<[u8]>) -> usize {
        (**self).register_font_bytes(bytes)
    }

    fn layout(&mut self, text: &str, style: &TextStyle, max_width: Option<f32>) -> TextLayout {
        (**self).layout(text, style, max_width)
    }

    fn layout_display(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
    ) -> TextLayout {
        (**self).layout_display(text, style, max_width)
    }

    fn drain_pending_fonts(&mut self) -> Vec<(FontId, FontData)> {
        (**self).drain_pending_fonts()
    }

    fn registered_fonts(&self) -> &[(FontId, FontData)] {
        (**self).registered_fonts()
    }

    fn has_pending_fonts(&self) -> bool {
        (**self).has_pending_fonts()
    }

    fn font_count(&self) -> usize {
        (**self).font_count()
    }
}

/// Zero-dependency no-op [`TextSystem`] for pure-headless builds and non-text tests.
///
/// Always produces empty [`TextLayout`] instances preserving the style's resolved
/// fallback line height and registers no font faces.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTextSystem;

impl NoopTextSystem {
    /// Create a new [`NoopTextSystem`].
    pub const fn new() -> Self {
        Self
    }
}

impl TextSystem for NoopTextSystem {
    fn register_font_bytes(&mut self, _bytes: Arc<[u8]>) -> usize {
        0
    }

    fn layout(&mut self, _text: &str, style: &TextStyle, _max_width: Option<f32>) -> TextLayout {
        let font_size = style.sanitized_font_size();
        TextLayout::empty(style.line_height.resolve_fallback(font_size))
    }

    fn drain_pending_fonts(&mut self) -> Vec<(FontId, FontData)> {
        Vec::new()
    }

    fn registered_fonts(&self) -> &[(FontId, FontData)] {
        &[]
    }

    fn has_pending_fonts(&self) -> bool {
        false
    }

    fn font_count(&self) -> usize {
        0
    }
}
