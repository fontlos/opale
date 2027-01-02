//! Backend-agnostic typography and paragraph styling descriptors.

use std::borrow::Cow;

/// Font weight on the standard OpenType 1..=1000 scale (`400` normal, `700` bold).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontWeight(f32);

impl FontWeight {
    /// Thin weight (`100`).
    pub const THIN: Self = Self(100.0);
    /// Extra-light weight (`200`).
    pub const EXTRA_LIGHT: Self = Self(200.0);
    /// Light weight (`300`).
    pub const LIGHT: Self = Self(300.0);
    /// Regular / normal weight (`400`).
    pub const NORMAL: Self = Self(400.0);
    /// Medium weight (`500`).
    pub const MEDIUM: Self = Self(500.0);
    /// Semi-bold weight (`600`).
    pub const SEMIBOLD: Self = Self(600.0);
    /// Bold weight (`700`).
    pub const BOLD: Self = Self(700.0);
    /// Extra-bold weight (`800`).
    pub const EXTRA_BOLD: Self = Self(800.0);
    /// Black / heavy weight (`900`).
    pub const BLACK: Self = Self(900.0);

    /// Create a font weight clamped to `1.0..=1000.0`, defaulting to `NORMAL` for non-finite values.
    pub fn new(weight: f32) -> Self {
        if weight.is_finite() {
            Self(weight.clamp(1.0, 1000.0))
        } else {
            Self::NORMAL
        }
    }

    /// Return the underlying numeric weight value.
    pub const fn value(self) -> f32 {
        self.0
    }
}

impl Default for FontWeight {
    fn default() -> Self {
        Self::NORMAL
    }
}

/// Font slant style.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum FontStyle {
    /// Upright roman style.
    #[default]
    Normal,
    /// True italic face (or synthetic slant if unavailable).
    Italic,
    /// Oblique slant with optional angle in degrees.
    Oblique(Option<f32>),
}

/// Primary font family selection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontFamily {
    /// Platform UI sans-serif font stack.
    #[default]
    SystemUi,
    /// Generic sans-serif family.
    SansSerif,
    /// Generic serif family.
    Serif,
    /// Generic monospace family.
    Monospace,
    /// Explicit font family name (for example `"Inter"` or `"Segoe UI"`).
    Named(Cow<'static, str>),
}

impl FontFamily {
    /// Select a named font family.
    pub fn named(name: impl Into<Cow<'static, str>>) -> Self {
        Self::Named(name.into())
    }
}

/// Horizontal text alignment within the layout width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// Align to the logical start edge (left for LTR, right for RTL).
    #[default]
    Start,
    /// Center each line horizontally.
    Center,
    /// Align to the logical end edge (right for LTR, left for RTL).
    End,
}

/// Line height specification in relative or absolute logical units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineHeight {
    /// Multiplier relative to `font_size` (for example `1.25`).
    Multiple(f32),
    /// Fixed line height in logical pixels.
    Px(f32),
}

impl Default for LineHeight {
    fn default() -> Self {
        Self::Multiple(1.25)
    }
}

impl LineHeight {
    /// Clamp non-finite or non-positive values to safe layout defaults.
    pub fn sanitized(self) -> Self {
        match self {
            Self::Multiple(factor) => Self::Multiple(if factor.is_finite() {
                factor.max(0.1)
            } else {
                1.25
            }),
            Self::Px(px) => Self::Px(if px.is_finite() { px.max(1.0) } else { 16.0 }),
        }
    }

    /// Resolve a fallback single-line height in logical pixels for empty or degenerate text.
    pub fn resolve_fallback(self, font_size: f32) -> f32 {
        let size = if font_size.is_finite() {
            font_size.max(1.0)
        } else {
            14.0
        };
        match self.sanitized() {
            Self::Multiple(factor) => (size * factor).max(1.0),
            Self::Px(px) => px,
        }
    }
}

/// Complete paragraph typography style for shaping and laying out text.
///
/// Paint color is intentionally separate from `TextStyle` so changing text
/// color only invalidates `PAINT` and never forces text re-shaping.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Font weight (`100`..`900`).
    pub weight: FontWeight,
    /// Slant style (`Normal`, `Italic`, `Oblique`).
    pub style: FontStyle,
    /// Primary font family.
    pub family: FontFamily,
    /// Line height specification.
    pub line_height: LineHeight,
    /// Horizontal paragraph alignment.
    pub align: TextAlign,
    /// Additional inter-character spacing in logical pixels.
    pub letter_spacing: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
            family: FontFamily::SystemUi,
            line_height: LineHeight::default(),
            align: TextAlign::Start,
            letter_spacing: 0.0,
        }
    }
}

impl TextStyle {
    /// Create a default `TextStyle` (`14.0px`, `NORMAL`, `SystemUi`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Return `font_size` clamped to a finite positive logical size (`>= 1.0`, defaulting to `14.0`).
    pub fn sanitized_font_size(&self) -> f32 {
        if self.font_size.is_finite() {
            self.font_size.max(1.0)
        } else {
            14.0
        }
    }

    /// Set font size in logical pixels.
    pub fn with_font_size(mut self, font_size: f32) -> Self {
        self.font_size = if font_size.is_finite() {
            font_size.max(1.0)
        } else {
            14.0
        };
        self
    }

    /// Set font weight.
    pub const fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    /// Set font slant style.
    pub const fn with_style(mut self, style: FontStyle) -> Self {
        self.style = style;
        self
    }

    /// Set primary font family.
    pub fn with_family(mut self, family: FontFamily) -> Self {
        self.family = family;
        self
    }

    /// Set line height.
    pub const fn with_line_height(mut self, line_height: LineHeight) -> Self {
        self.line_height = line_height;
        self
    }

    /// Set horizontal paragraph alignment.
    pub const fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Set extra letter spacing in logical pixels.
    pub fn with_letter_spacing(mut self, spacing: f32) -> Self {
        self.letter_spacing = if spacing.is_finite() { spacing } else { 0.0 };
        self
    }
}
