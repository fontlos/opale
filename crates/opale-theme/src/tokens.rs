//! Layer 1 foundation design tokens: semantic colors, spacing, radii,
//! typography roles, elevation shadows, metrics, and control state/size enums.

use std::ops::{Index, IndexMut};

use opale_scene::{BoxShadow, Brush, Color, Gradient, Point, Rect};
use opale_text::{FontFamily, FontWeight, LineHeight, TextStyle};

/// Unified interaction state shared across themed Opale controls.
///
/// Precedence from highest to lowest: `Disabled > Active > Hover > Focus > Normal`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ControlState {
    /// Resting interactive state.
    #[default]
    Normal,
    /// Pointer is hovering over the control.
    Hover,
    /// Control currently holds keyboard focus.
    Focus,
    /// Control is actively being pressed or dragged.
    Active,
    /// Control (or an ancestor subtree) is disabled.
    Disabled,
}

impl ControlState {
    /// Resolve the dominant [`ControlState`] from orthogonal interaction flags.
    pub const fn resolve(disabled: bool, active: bool, hovered: bool, focused: bool) -> Self {
        if disabled {
            Self::Disabled
        } else if active {
            Self::Active
        } else if hovered {
            Self::Hover
        } else if focused {
            Self::Focus
        } else {
            Self::Normal
        }
    }
}

/// Semantic size scale shared across built-in and upper-layer controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ControlSize {
    /// Compact control size suitable for toolbars, badges, and dense lists.
    Sm,
    /// Standard default control size.
    #[default]
    Md,
    /// Prominent control size for primary actions and spacious forms.
    Lg,
}

/// Application-level theme selection mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    /// Always use the built-in dark theme.
    #[default]
    Dark,
    /// Always use the built-in light theme.
    Light,
    /// Automatically follow OS light/dark appearance changes (`PlatformEvent::ThemeChanged`).
    System,
}

/// Semantic color slot resolved directly against [`ThemeColors`].
///
/// Passing a `ColorToken` to a styled view avoids reactive closures and
/// `use_theme()` plumbing: the widget resolves the token against the active
/// scoped [`Theme`](crate::Theme) during painting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum ColorToken {
    /// Window / page backdrop background.
    Backdrop = 0,
    /// Primary card or panel surface.
    Surface = 1,
    /// Secondary control surface (default buttons, inputs, chips).
    SurfaceElevated = 2,
    /// Hovered secondary surface fill.
    SurfaceHover = 3,
    /// Pressed / active secondary surface fill.
    SurfaceActive = 4,
    /// Primary body text color.
    Text = 5,
    /// Secondary / placeholder / caption text color.
    TextMuted = 6,
    /// Text color for disabled controls.
    TextDisabled = 7,
    /// High-contrast foreground text placed on [`Primary`](Self::Primary) fills.
    OnPrimary = 8,
    /// High-contrast foreground text placed on [`Danger`](Self::Danger) fills.
    OnDanger = 9,
    /// Primary accent fill.
    Primary = 10,
    /// Hovered primary accent fill.
    PrimaryHover = 11,
    /// Pressed primary accent fill.
    PrimaryActive = 12,
    /// Positive / healthy status accent.
    Success = 13,
    /// Warning / attention status accent.
    Warning = 14,
    /// Destructive / error accent fill.
    Danger = 15,
    /// Hovered destructive accent fill.
    DangerHover = 16,
    /// Pressed destructive accent fill.
    DangerActive = 17,
    /// Subtle structural divider or container border.
    Border = 18,
    /// Stronger interactive control border.
    BorderStrong = 19,
    /// Keyboard focus ring and active input border color.
    FocusRing = 20,
    /// Text input caret and IME preedit underline color.
    Caret = 21,
    /// Text selection highlight fill.
    Selection = 22,
    /// Default elevation drop-shadow color.
    Shadow = 23,
}

impl ColorToken {
    /// Total number of semantic color tokens in [`ThemeColors`].
    pub const COUNT: usize = 24;

    /// Combine this token with an alpha multiplier (`0.0..=1.0`) without closures.
    pub const fn alpha(self, alpha: f32) -> ColorSpec {
        ColorSpec::TokenAlpha(self, alpha)
    }
}

/// Compact color specification unifying literal sRGB [`Color`] values and theme [`ColorToken`]s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorSpec {
    /// Concrete literal color independent of the active theme.
    Fixed(Color),
    /// Semantic token resolved from [`ThemeColors`] at paint time.
    Token(ColorToken),
    /// Semantic token resolved from [`ThemeColors`] with its alpha multiplied by the given factor.
    TokenAlpha(ColorToken, f32),
}

impl ColorSpec {
    /// Whether this specification depends on the active [`Theme`](crate::Theme).
    pub const fn is_themed(self) -> bool {
        !matches!(self, Self::Fixed(_))
    }

    /// Return a copy of this color specification with an explicit alpha multiplier.
    pub fn with_alpha(self, alpha: f32) -> Self {
        let clamped = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        match self {
            Self::Fixed(color) => Self::Fixed(color.multiply_alpha(clamped)),
            Self::Token(token) => Self::TokenAlpha(token, clamped),
            Self::TokenAlpha(token, prev) => {
                Self::TokenAlpha(token, (prev * clamped).clamp(0.0, 1.0))
            }
        }
    }

    /// Resolve this specification into a concrete sRGB [`Color`].
    pub fn resolve(self, colors: &ThemeColors) -> Color {
        match self {
            Self::Fixed(color) => color,
            Self::Token(token) => colors.get(token),
            Self::TokenAlpha(token, alpha) => {
                let factor = if alpha.is_finite() {
                    alpha.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                colors.get(token).multiply_alpha(factor)
            }
        }
    }
}

impl From<Color> for ColorSpec {
    fn from(color: Color) -> Self {
        Self::Fixed(color)
    }
}

impl From<ColorToken> for ColorSpec {
    fn from(token: ColorToken) -> Self {
        Self::Token(token)
    }
}

/// Bounds-relative linear gradient supporting both literal [`Color`] and themed [`ColorToken`] stops.
///
/// Start and end coordinates are normalized in `0.0..=1.0` box space so the gradient
/// automatically adapts to any laid-out size and hot-swaps colors on dark/light theme changes.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearGradient {
    /// Normalized start point in `0.0..=1.0` box coordinates.
    pub start: (f64, f64),
    /// Normalized end point in `0.0..=1.0` box coordinates.
    pub end: (f64, f64),
    /// Ordered `(offset, color)` stops with offsets in `0.0..=1.0`.
    pub stops: Vec<(f32, ColorSpec)>,
}

impl LinearGradient {
    /// Create a linear gradient between normalized box coordinates `start` and `end`.
    pub fn new(start: (f64, f64), end: (f64, f64), stops: Vec<(f32, ColorSpec)>) -> Self {
        Self { start, end, stops }
    }

    /// Create a left-to-right linear gradient between two colors or semantic tokens.
    pub fn horizontal(start_color: impl Into<ColorSpec>, end_color: impl Into<ColorSpec>) -> Self {
        Self::new(
            (0.0, 0.5),
            (1.0, 0.5),
            vec![(0.0, start_color.into()), (1.0, end_color.into())],
        )
    }

    /// Create a top-to-bottom linear gradient between two colors or semantic tokens.
    pub fn vertical(start_color: impl Into<ColorSpec>, end_color: impl Into<ColorSpec>) -> Self {
        Self::new(
            (0.5, 0.0),
            (0.5, 1.0),
            vec![(0.0, start_color.into()), (1.0, end_color.into())],
        )
    }

    /// Create a top-left to bottom-right diagonal linear gradient.
    pub fn diagonal(start_color: impl Into<ColorSpec>, end_color: impl Into<ColorSpec>) -> Self {
        Self::new(
            (0.0, 0.0),
            (1.0, 1.0),
            vec![(0.0, start_color.into()), (1.0, end_color.into())],
        )
    }

    /// Append an additional color stop at `offset` (`0.0..=1.0`) and keep stops sorted.
    pub fn with_stop(mut self, offset: f32, color: impl Into<ColorSpec>) -> Self {
        let clamped = if offset.is_finite() {
            offset.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.stops.push((clamped, color.into()));
        self.stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        self
    }

    /// Whether any stop depends on the active [`Theme`](crate::Theme).
    pub fn is_themed(&self) -> bool {
        self.stops.iter().any(|(_, spec)| spec.is_themed())
    }

    /// Resolve this gradient against `bounds` and `colors` into a concrete [`Brush`].
    pub fn resolve(&self, bounds: Rect, colors: Option<&ThemeColors>) -> Brush {
        let p0 = Point::new(
            bounds.x0 + bounds.width() * self.start.0,
            bounds.y0 + bounds.height() * self.start.1,
        );
        let p1 = Point::new(
            bounds.x0 + bounds.width() * self.end.0,
            bounds.y0 + bounds.height() * self.end.1,
        );
        let resolved: Vec<(f32, Color)> = self
            .stops
            .iter()
            .filter_map(|(offset, spec)| {
                let color = match (spec, colors) {
                    (ColorSpec::Fixed(c), _) => *c,
                    (spec, Some(palette)) => spec.resolve(palette),
                    (_, None) => return None,
                };
                let off = if offset.is_finite() {
                    offset.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                Some((off, color))
            })
            .collect();
        if resolved.is_empty() {
            return Brush::Solid(Color::TRANSPARENT);
        }
        Brush::Gradient(Gradient::new_linear(p0, p1).with_stops(resolved.as_slice()))
    }
}

/// Semantic color palette exposed by [`Theme`](crate::Theme).
///
/// Field layout is kept flat and `#[repr(C)]` with uniform [`Color`] fields so
/// direct named access (`theme.colors.primary`) and indexed [`ColorToken`] lookup
/// are both zero-overhead.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct ThemeColors {
    /// Window / page backdrop background.
    pub backdrop: Color,
    /// Primary card or panel surface.
    pub surface: Color,
    /// Secondary control surface (default buttons, inputs, chips).
    pub surface_elevated: Color,
    /// Hovered secondary surface fill.
    pub surface_hover: Color,
    /// Pressed / active secondary surface fill.
    pub surface_active: Color,
    /// Primary body text color.
    pub text: Color,
    /// Secondary / placeholder / caption text color.
    pub text_muted: Color,
    /// Text color for disabled controls.
    pub text_disabled: Color,
    /// High-contrast foreground text placed on [`primary`](Self::primary) fills.
    pub on_primary: Color,
    /// High-contrast foreground text placed on [`danger`](Self::danger) fills.
    pub on_danger: Color,
    /// Primary accent fill.
    pub primary: Color,
    /// Hovered primary accent fill.
    pub primary_hover: Color,
    /// Pressed primary accent fill.
    pub primary_active: Color,
    /// Positive / healthy status accent.
    pub success: Color,
    /// Warning / attention status accent.
    pub warning: Color,
    /// Destructive / error accent fill.
    pub danger: Color,
    /// Hovered destructive accent fill.
    pub danger_hover: Color,
    /// Pressed destructive accent fill.
    pub danger_active: Color,
    /// Subtle structural divider or container border.
    pub border: Color,
    /// Stronger interactive control border.
    pub border_strong: Color,
    /// Keyboard focus ring and active input border color.
    pub focus_ring: Color,
    /// Text input caret and IME preedit underline color.
    pub caret: Color,
    /// Text selection highlight fill.
    pub selection: Color,
    /// Default elevation drop-shadow color.
    pub shadow: Color,
}

impl ThemeColors {
    /// Resolve a [`ColorToken`] directly from this palette.
    pub const fn get(&self, token: ColorToken) -> Color {
        match token {
            ColorToken::Backdrop => self.backdrop,
            ColorToken::Surface => self.surface,
            ColorToken::SurfaceElevated => self.surface_elevated,
            ColorToken::SurfaceHover => self.surface_hover,
            ColorToken::SurfaceActive => self.surface_active,
            ColorToken::Text => self.text,
            ColorToken::TextMuted => self.text_muted,
            ColorToken::TextDisabled => self.text_disabled,
            ColorToken::OnPrimary => self.on_primary,
            ColorToken::OnDanger => self.on_danger,
            ColorToken::Primary => self.primary,
            ColorToken::PrimaryHover => self.primary_hover,
            ColorToken::PrimaryActive => self.primary_active,
            ColorToken::Success => self.success,
            ColorToken::Warning => self.warning,
            ColorToken::Danger => self.danger,
            ColorToken::DangerHover => self.danger_hover,
            ColorToken::DangerActive => self.danger_active,
            ColorToken::Border => self.border,
            ColorToken::BorderStrong => self.border_strong,
            ColorToken::FocusRing => self.focus_ring,
            ColorToken::Caret => self.caret,
            ColorToken::Selection => self.selection,
            ColorToken::Shadow => self.shadow,
        }
    }

    /// Borrow a [`ColorToken`] slot mutably.
    pub const fn get_mut(&mut self, token: ColorToken) -> &mut Color {
        match token {
            ColorToken::Backdrop => &mut self.backdrop,
            ColorToken::Surface => &mut self.surface,
            ColorToken::SurfaceElevated => &mut self.surface_elevated,
            ColorToken::SurfaceHover => &mut self.surface_hover,
            ColorToken::SurfaceActive => &mut self.surface_active,
            ColorToken::Text => &mut self.text,
            ColorToken::TextMuted => &mut self.text_muted,
            ColorToken::TextDisabled => &mut self.text_disabled,
            ColorToken::OnPrimary => &mut self.on_primary,
            ColorToken::OnDanger => &mut self.on_danger,
            ColorToken::Primary => &mut self.primary,
            ColorToken::PrimaryHover => &mut self.primary_hover,
            ColorToken::PrimaryActive => &mut self.primary_active,
            ColorToken::Success => &mut self.success,
            ColorToken::Warning => &mut self.warning,
            ColorToken::Danger => &mut self.danger,
            ColorToken::DangerHover => &mut self.danger_hover,
            ColorToken::DangerActive => &mut self.danger_active,
            ColorToken::Border => &mut self.border,
            ColorToken::BorderStrong => &mut self.border_strong,
            ColorToken::FocusRing => &mut self.focus_ring,
            ColorToken::Caret => &mut self.caret,
            ColorToken::Selection => &mut self.selection,
            ColorToken::Shadow => &mut self.shadow,
        }
    }

    /// Borrow a [`ColorToken`] slot immutably.
    pub const fn get_ref(&self, token: ColorToken) -> &Color {
        match token {
            ColorToken::Backdrop => &self.backdrop,
            ColorToken::Surface => &self.surface,
            ColorToken::SurfaceElevated => &self.surface_elevated,
            ColorToken::SurfaceHover => &self.surface_hover,
            ColorToken::SurfaceActive => &self.surface_active,
            ColorToken::Text => &self.text,
            ColorToken::TextMuted => &self.text_muted,
            ColorToken::TextDisabled => &self.text_disabled,
            ColorToken::OnPrimary => &self.on_primary,
            ColorToken::OnDanger => &self.on_danger,
            ColorToken::Primary => &self.primary,
            ColorToken::PrimaryHover => &self.primary_hover,
            ColorToken::PrimaryActive => &self.primary_active,
            ColorToken::Success => &self.success,
            ColorToken::Warning => &self.warning,
            ColorToken::Danger => &self.danger,
            ColorToken::DangerHover => &self.danger_hover,
            ColorToken::DangerActive => &self.danger_active,
            ColorToken::Border => &self.border,
            ColorToken::BorderStrong => &self.border_strong,
            ColorToken::FocusRing => &self.focus_ring,
            ColorToken::Caret => &self.caret,
            ColorToken::Selection => &self.selection,
            ColorToken::Shadow => &self.shadow,
        }
    }
}

impl Index<ColorToken> for ThemeColors {
    type Output = Color;

    fn index(&self, token: ColorToken) -> &Self::Output {
        self.get_ref(token)
    }
}

impl IndexMut<ColorToken> for ThemeColors {
    fn index_mut(&mut self, token: ColorToken) -> &mut Self::Output {
        self.get_mut(token)
    }
}

/// Semantic drop-shadow elevation level resolved from [`ThemeShadows`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Elevation {
    /// No elevation shadow.
    #[default]
    None,
    /// Subtle elevation for controls, popovers, and chips.
    Sm,
    /// Medium elevation for hero blocks and floating panels.
    Md,
    /// Prominent elevation for primary cards and dialogs.
    Lg,
}

/// Compact shadow specification unifying literal [`BoxShadow`] values and semantic [`Elevation`] levels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShadowSpec {
    /// Concrete literal box shadow independent of the active theme.
    Fixed(BoxShadow),
    /// Semantic elevation level resolved from [`ThemeShadows`] at paint time.
    Token(Elevation),
}

impl ShadowSpec {
    /// Whether this specification depends on the active [`Theme`](crate::Theme).
    pub const fn is_themed(self) -> bool {
        matches!(self, Self::Token(_))
    }

    /// Resolve this specification into an optional concrete [`BoxShadow`].
    pub const fn resolve(self, shadows: &ThemeShadows) -> Option<BoxShadow> {
        match self {
            Self::Fixed(shadow) => Some(shadow),
            Self::Token(elevation) => shadows.get(elevation),
        }
    }
}

impl From<BoxShadow> for ShadowSpec {
    fn from(shadow: BoxShadow) -> Self {
        Self::Fixed(shadow)
    }
}

impl From<Elevation> for ShadowSpec {
    fn from(elevation: Elevation) -> Self {
        Self::Token(elevation)
    }
}

/// Elevation shadow presets derived from [`ThemeColors::shadow`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeShadows {
    /// Subtle shadow preset (`Elevation::Sm`).
    pub sm: BoxShadow,
    /// Medium shadow preset (`Elevation::Md`).
    pub md: BoxShadow,
    /// Prominent card/dialog shadow preset (`Elevation::Lg`).
    pub lg: BoxShadow,
}

impl ThemeShadows {
    /// Derive default elevation shadows from a base shadow color.
    pub fn from_shadow_color(shadow: Color) -> Self {
        Self {
            sm: BoxShadow::drop(0.0, 2.0, 8.0, shadow.multiply_alpha(0.65)),
            md: BoxShadow::drop(0.0, 10.0, 24.0, shadow.multiply_alpha(0.85)),
            lg: BoxShadow::drop(0.0, 20.0, 42.0, shadow),
        }
    }

    /// Resolve an [`Elevation`] preset into an optional [`BoxShadow`].
    pub const fn get(&self, elevation: Elevation) -> Option<BoxShadow> {
        match elevation {
            Elevation::None => None,
            Elevation::Sm => Some(self.sm),
            Elevation::Md => Some(self.md),
            Elevation::Lg => Some(self.lg),
        }
    }
}

/// Default spacing scale in logical pixels exposed by [`Theme`](crate::Theme).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeSpacing {
    /// Extra-small spacing (`4.0`).
    pub xs: f64,
    /// Small spacing (`8.0`).
    pub sm: f64,
    /// Medium spacing (`12.0`).
    pub md: f64,
    /// Large spacing (`16.0`).
    pub lg: f64,
    /// Extra-large spacing (`24.0`).
    pub xl: f64,
}

impl Default for ThemeSpacing {
    fn default() -> Self {
        Self {
            xs: 4.0,
            sm: 8.0,
            md: 12.0,
            lg: 16.0,
            xl: 24.0,
        }
    }
}

/// Default corner radius scale in logical pixels exposed by [`Theme`](crate::Theme).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeRadii {
    /// Extra-small radius (`4.0`, subtle chips/indicators).
    pub xs: f64,
    /// Small radius (`8.0`, compact buttons and badges).
    pub sm: f64,
    /// Medium radius (`10.0`, inputs and standard controls).
    pub md: f64,
    /// Large radius (`12.0`, prominent controls and list items).
    pub lg: f64,
    /// Extra-large radius (`20.0`, cards and panels).
    pub xl: f64,
}

impl Default for ThemeRadii {
    fn default() -> Self {
        Self {
            xs: 4.0,
            sm: 8.0,
            md: 10.0,
            lg: 12.0,
            xl: 20.0,
        }
    }
}

/// Semantic typography role resolved from [`ThemeTypography`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextRole {
    /// Small caption, badge, or metadata text.
    Caption,
    /// Standard body copy and default label text.
    #[default]
    Body,
    /// Emphasized body text (labels, list titles).
    BodyStrong,
    /// Subsection heading or card subtitle.
    Subtitle,
    /// Primary section or panel heading.
    Heading,
}

/// Typographic metrics for a single [`TextRole`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextRoleStyle {
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Font weight.
    pub weight: FontWeight,
    /// Line height specification.
    pub line_height: LineHeight,
}

impl TextRoleStyle {
    /// Construct a [`TextRoleStyle`].
    pub const fn new(font_size: f32, weight: FontWeight, line_height: LineHeight) -> Self {
        Self {
            font_size,
            weight,
            line_height,
        }
    }
}

/// Default typography families and semantic role scale exposed by [`Theme`](crate::Theme).
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeTypography {
    /// Default proportional UI font family.
    pub font_family: FontFamily,
    /// Default monospace font family.
    pub mono_family: FontFamily,
    /// Caption / badge typography role.
    pub caption: TextRoleStyle,
    /// Standard body typography role.
    pub body: TextRoleStyle,
    /// Emphasized body typography role.
    pub body_strong: TextRoleStyle,
    /// Subtitle typography role.
    pub subtitle: TextRoleStyle,
    /// Section heading typography role.
    pub heading: TextRoleStyle,
}

impl Default for ThemeTypography {
    fn default() -> Self {
        Self {
            font_family: FontFamily::SansSerif,
            mono_family: FontFamily::Monospace,
            caption: TextRoleStyle::new(12.0, FontWeight::NORMAL, LineHeight::Multiple(1.25)),
            body: TextRoleStyle::new(14.0, FontWeight::NORMAL, LineHeight::Multiple(1.3)),
            body_strong: TextRoleStyle::new(14.0, FontWeight::SEMIBOLD, LineHeight::Multiple(1.3)),
            subtitle: TextRoleStyle::new(16.0, FontWeight::SEMIBOLD, LineHeight::Multiple(1.25)),
            heading: TextRoleStyle::new(20.0, FontWeight::BOLD, LineHeight::Multiple(1.2)),
        }
    }
}

impl ThemeTypography {
    /// Retrieve the [`TextRoleStyle`] metrics for `role`.
    pub const fn role(&self, role: TextRole) -> TextRoleStyle {
        match role {
            TextRole::Caption => self.caption,
            TextRole::Body => self.body,
            TextRole::BodyStrong => self.body_strong,
            TextRole::Subtitle => self.subtitle,
            TextRole::Heading => self.heading,
        }
    }

    /// Build a complete [`TextStyle`] for `role` using [`font_family`](Self::font_family).
    pub fn text_style(&self, role: TextRole) -> TextStyle {
        let spec = self.role(role);
        TextStyle::default()
            .with_family(self.font_family.clone())
            .with_font_size(spec.font_size)
            .with_weight(spec.weight)
            .with_line_height(spec.line_height)
    }
}

/// Shared structural chrome metrics exposed by [`Theme`](crate::Theme).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeMetrics {
    /// Standard control and card border stroke width in logical pixels.
    pub border_width: f64,
    /// Keyboard focus ring stroke width in logical pixels.
    pub focus_ring_width: f64,
    /// Visual alpha multiplier used when dimming custom colors in disabled states.
    pub disabled_opacity: f32,
}

impl Default for ThemeMetrics {
    fn default() -> Self {
        Self {
            border_width: 1.0,
            focus_ring_width: 2.0,
            disabled_opacity: 0.45,
        }
    }
}
