//! Layer 2 built-in component default themes ([`ComponentThemes`], [`ButtonTheme`],
//! [`TextInputTheme`], [`ScrollbarTheme`]).
//!
//! Component themes are derived automatically from Layer 1 foundation tokens via
//! [`ComponentThemes::from_tokens`], so updating base colors or radii cascades
//! cleanly, while any individual component metric or state color can also be
//! customized globally or per subtree.

use opale_core::layout::EdgeInsets;
use opale_scene::Color;
use opale_text::FontWeight;

use crate::tokens::{
    ControlSize, ControlState, ThemeColors, ThemeMetrics, ThemeRadii, ThemeTypography,
};

/// Visual style variant for buttons resolved from [`ButtonTheme`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonVariant {
    /// Standard secondary surface button (`surface_elevated` + subtle border).
    #[default]
    Secondary,
    /// High-emphasis primary action button (`primary` fill + `on_primary` foreground).
    Primary,
    /// Destructive action button (`danger` fill + `on_danger` foreground).
    Danger,
    /// Transparent button revealing surface tint on hover and press.
    Ghost,
}

/// Size-specific layout and typography defaults for buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonSizeStyle {
    /// Inner content padding around the button label or icon.
    pub padding: EdgeInsets,
    /// Minimum button height in logical pixels.
    pub min_height: f64,
    /// Corner radius in logical pixels.
    pub radius: f64,
    /// Default label font size in logical pixels.
    pub font_size: f32,
    /// Default label font weight.
    pub font_weight: FontWeight,
}

impl ButtonSizeStyle {
    pub(crate) fn layout_eq(&self, other: &Self) -> bool {
        self.padding == other.padding
            && self.min_height == other.min_height
            && self.font_size == other.font_size
            && self.font_weight == other.font_weight
    }
}

/// Visual colors and border for a single button interaction state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonStateStyle {
    /// Button background fill color.
    pub background: Color,
    /// Default foreground color propagated to descendant text/icons.
    pub foreground: Color,
    /// Optional unfocused border `(width, color)`.
    pub border: Option<(f64, Color)>,
}

/// Complete per-state visual palette for one [`ButtonVariant`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonVariantPalette {
    /// Resting visual style.
    pub normal: ButtonStateStyle,
    /// Pointer hover visual style.
    pub hover: ButtonStateStyle,
    /// Active / pressed visual style.
    pub active: ButtonStateStyle,
    /// Focused (non-hovered, non-pressed) visual style.
    pub focus: ButtonStateStyle,
    /// Disabled visual style.
    pub disabled: ButtonStateStyle,
    /// Focus ring `(width, color)` drawn whenever the enabled button holds keyboard focus.
    pub focus_ring: (f64, Color),
}

impl ButtonVariantPalette {
    /// Resolve the visual style for `state`.
    pub const fn for_state(&self, state: ControlState) -> ButtonStateStyle {
        match state {
            ControlState::Normal => self.normal,
            ControlState::Hover => self.hover,
            ControlState::Active => self.active,
            ControlState::Focus => self.focus,
            ControlState::Disabled => self.disabled,
        }
    }
}

/// Default sizing and per-variant state styles for buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonTheme {
    /// Compact button metrics (`ControlSize::Sm`).
    pub sm: ButtonSizeStyle,
    /// Standard button metrics (`ControlSize::Md`).
    pub md: ButtonSizeStyle,
    /// Prominent button metrics (`ControlSize::Lg`).
    pub lg: ButtonSizeStyle,
    /// Palette for [`ButtonVariant::Secondary`].
    pub secondary: ButtonVariantPalette,
    /// Palette for [`ButtonVariant::Primary`].
    pub primary: ButtonVariantPalette,
    /// Palette for [`ButtonVariant::Danger`].
    pub danger: ButtonVariantPalette,
    /// Palette for [`ButtonVariant::Ghost`].
    pub ghost: ButtonVariantPalette,
}

impl ButtonTheme {
    /// Derive default button metrics and variant palettes from foundation tokens.
    pub fn from_tokens(
        colors: &ThemeColors,
        radii: &ThemeRadii,
        typography: &ThemeTypography,
        metrics: &ThemeMetrics,
    ) -> Self {
        let bw = metrics.border_width;
        let fw = metrics.focus_ring_width;
        let disabled_surface = colors.surface_elevated.with_alpha(0.55);
        let disabled_secondary = colors.surface_elevated.with_alpha(0.50);

        let secondary = ButtonVariantPalette {
            normal: ButtonStateStyle {
                background: colors.surface_elevated,
                foreground: colors.text,
                border: Some((bw, colors.border_strong)),
            },
            hover: ButtonStateStyle {
                background: colors.surface_hover,
                foreground: colors.text,
                border: Some((bw, colors.border_strong)),
            },
            active: ButtonStateStyle {
                background: colors.surface_active,
                foreground: colors.text,
                border: Some((bw, colors.border_strong)),
            },
            focus: ButtonStateStyle {
                background: colors.surface_elevated,
                foreground: colors.text,
                border: Some((bw, colors.border_strong)),
            },
            disabled: ButtonStateStyle {
                background: disabled_secondary,
                foreground: colors.text_disabled,
                border: Some((bw, colors.border)),
            },
            focus_ring: (fw, colors.focus_ring),
        };

        // Primary / Danger 实色按钮禁用态回落中性弱化表面, 聚焦时采用高对比度内焦点环.
        let primary = ButtonVariantPalette {
            normal: ButtonStateStyle {
                background: colors.primary,
                foreground: colors.on_primary,
                border: None,
            },
            hover: ButtonStateStyle {
                background: colors.primary_hover,
                foreground: colors.on_primary,
                border: None,
            },
            active: ButtonStateStyle {
                background: colors.primary_active,
                foreground: colors.on_primary,
                border: None,
            },
            focus: ButtonStateStyle {
                background: colors.primary,
                foreground: colors.on_primary,
                border: None,
            },
            disabled: ButtonStateStyle {
                background: disabled_surface,
                foreground: colors.text_disabled,
                border: Some((bw, colors.border)),
            },
            focus_ring: (fw, colors.on_primary.with_alpha(0.85)),
        };

        let danger = ButtonVariantPalette {
            normal: ButtonStateStyle {
                background: colors.danger,
                foreground: colors.on_danger,
                border: None,
            },
            hover: ButtonStateStyle {
                background: colors.danger_hover,
                foreground: colors.on_danger,
                border: None,
            },
            active: ButtonStateStyle {
                background: colors.danger_active,
                foreground: colors.on_danger,
                border: None,
            },
            focus: ButtonStateStyle {
                background: colors.danger,
                foreground: colors.on_danger,
                border: None,
            },
            disabled: ButtonStateStyle {
                background: disabled_surface,
                foreground: colors.text_disabled,
                border: Some((bw, colors.border)),
            },
            focus_ring: (fw, colors.on_danger.with_alpha(0.85)),
        };

        let ghost = ButtonVariantPalette {
            normal: ButtonStateStyle {
                background: Color::TRANSPARENT,
                foreground: colors.text,
                border: None,
            },
            hover: ButtonStateStyle {
                background: colors.surface_hover,
                foreground: colors.text,
                border: None,
            },
            active: ButtonStateStyle {
                background: colors.surface_active,
                foreground: colors.text,
                border: None,
            },
            focus: ButtonStateStyle {
                background: Color::TRANSPARENT,
                foreground: colors.text,
                border: None,
            },
            disabled: ButtonStateStyle {
                background: Color::TRANSPARENT,
                foreground: colors.text_disabled,
                border: None,
            },
            focus_ring: (fw, colors.focus_ring),
        };

        Self {
            sm: ButtonSizeStyle {
                padding: EdgeInsets::symmetric(10.0, 4.0),
                min_height: 28.0,
                radius: radii.sm,
                font_size: typography.caption.font_size,
                font_weight: FontWeight::MEDIUM,
            },
            md: ButtonSizeStyle {
                padding: EdgeInsets::symmetric(16.0, 9.0),
                min_height: 36.0,
                radius: radii.md,
                font_size: typography.body.font_size,
                font_weight: FontWeight::SEMIBOLD,
            },
            lg: ButtonSizeStyle {
                padding: EdgeInsets::symmetric(20.0, 11.0),
                min_height: 44.0,
                radius: radii.lg,
                font_size: typography.body.font_size + 1.0,
                font_weight: FontWeight::SEMIBOLD,
            },
            secondary,
            primary,
            danger,
            ghost,
        }
    }

    /// Look up size metrics for `size`.
    pub const fn size_style(&self, size: ControlSize) -> ButtonSizeStyle {
        match size {
            ControlSize::Sm => self.sm,
            ControlSize::Md => self.md,
            ControlSize::Lg => self.lg,
        }
    }

    /// Look up the variant palette for `variant`.
    pub const fn palette(&self, variant: ButtonVariant) -> &ButtonVariantPalette {
        match variant {
            ButtonVariant::Secondary => &self.secondary,
            ButtonVariant::Primary => &self.primary,
            ButtonVariant::Danger => &self.danger,
            ButtonVariant::Ghost => &self.ghost,
        }
    }

    /// Resolve the state style for `(variant, state)`.
    pub const fn resolve(&self, variant: ButtonVariant, state: ControlState) -> ButtonStateStyle {
        self.palette(variant).for_state(state)
    }

    pub(crate) fn layout_eq(&self, other: &Self) -> bool {
        self.sm.layout_eq(&other.sm) && self.md.layout_eq(&other.md) && self.lg.layout_eq(&other.lg)
    }
}

/// Size-specific layout and typography defaults for text inputs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInputSizeStyle {
    /// Inner content padding around the editable text area.
    pub padding: EdgeInsets,
    /// Minimum input height in logical pixels.
    pub min_height: f64,
    /// Corner radius in logical pixels.
    pub radius: f64,
    /// Default input font size in logical pixels.
    pub font_size: f32,
}

impl TextInputSizeStyle {
    pub(crate) fn layout_eq(&self, other: &Self) -> bool {
        self.padding == other.padding
            && self.min_height == other.min_height
            && self.font_size == other.font_size
    }
}

/// Default sizing, chrome, and colors for single-line and multi-line text inputs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInputTheme {
    /// Compact input metrics (`ControlSize::Sm`).
    pub sm: TextInputSizeStyle,
    /// Standard input metrics (`ControlSize::Md`).
    pub md: TextInputSizeStyle,
    /// Prominent input metrics (`ControlSize::Lg`).
    pub lg: TextInputSizeStyle,
    /// Default preferred width in logical pixels when unconstrained.
    pub default_width: f64,
    /// Caret bar thickness in logical pixels.
    pub caret_width: f64,
    /// Active text color.
    pub text: Color,
    /// Disabled text color.
    pub text_disabled: Color,
    /// Placeholder text color.
    pub placeholder: Color,
    /// Caret and IME preedit underline color.
    pub caret: Color,
    /// Text selection highlight fill color.
    pub selection: Color,
    /// Enabled background fill color.
    pub background: Color,
    /// Disabled background fill color.
    pub background_disabled: Color,
    /// Unfocused enabled border `(width, color)`.
    pub border: (f64, Color),
    /// Disabled border `(width, color)`.
    pub border_disabled: (f64, Color),
    /// Focused border `(width, color)`.
    pub focus_border: (f64, Color),
}

impl TextInputTheme {
    /// Derive default text input metrics and colors from foundation tokens.
    pub fn from_tokens(
        colors: &ThemeColors,
        radii: &ThemeRadii,
        typography: &ThemeTypography,
        metrics: &ThemeMetrics,
    ) -> Self {
        let bw = metrics.border_width;
        let fw = metrics.focus_ring_width;
        Self {
            sm: TextInputSizeStyle {
                padding: EdgeInsets::symmetric(10.0, 5.0),
                min_height: 30.0,
                radius: radii.sm,
                font_size: typography.caption.font_size + 1.0,
            },
            md: TextInputSizeStyle {
                padding: EdgeInsets::symmetric(12.0, 9.0),
                min_height: 38.0,
                radius: radii.md,
                font_size: typography.body.font_size,
            },
            lg: TextInputSizeStyle {
                padding: EdgeInsets::symmetric(14.0, 11.0),
                min_height: 44.0,
                radius: radii.lg,
                font_size: typography.body.font_size + 1.0,
            },
            default_width: 240.0,
            caret_width: 1.5,
            text: colors.text,
            text_disabled: colors.text_disabled,
            placeholder: colors.text_muted,
            caret: colors.caret,
            selection: colors.selection,
            background: colors.surface_elevated,
            background_disabled: colors.surface_elevated.with_alpha(0.55),
            border: (bw, colors.border_strong),
            border_disabled: (bw, colors.border),
            focus_border: (fw, colors.focus_ring),
        }
    }

    /// Look up size metrics for `size`.
    pub const fn size_style(&self, size: ControlSize) -> TextInputSizeStyle {
        match size {
            ControlSize::Sm => self.sm,
            ControlSize::Md => self.md,
            ControlSize::Lg => self.lg,
        }
    }

    pub(crate) fn layout_eq(&self, other: &Self) -> bool {
        self.sm.layout_eq(&other.sm)
            && self.md.layout_eq(&other.md)
            && self.lg.layout_eq(&other.lg)
            && self.default_width == other.default_width
    }
}

/// Default sizing and colors for overlay scrollbars used by scrollable containers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarTheme {
    /// Scrollbar thumb thickness in logical pixels (width for vertical, height for horizontal).
    pub thickness: f64,
    /// Minimum thumb length in logical pixels so long content remains easy to grab.
    pub min_thumb_length: f64,
    /// Inset padding between the viewport edge and the scrollbar track in logical pixels.
    pub inset: f64,
    /// Corner radius of the scrollbar track and thumb in logical pixels.
    pub radius: f64,
    /// Resting track background color.
    pub track: Color,
    /// Track background color while hovered or dragging.
    pub track_hover: Color,
    /// Resting thumb fill color.
    pub thumb: Color,
    /// Hovered thumb fill color.
    pub thumb_hover: Color,
    /// Active / dragging thumb fill color.
    pub thumb_active: Color,
}

impl ScrollbarTheme {
    /// Derive default overlay scrollbar metrics and colors from foundation tokens.
    pub fn from_tokens(colors: &ThemeColors) -> Self {
        Self {
            thickness: 6.0,
            min_thumb_length: 28.0,
            inset: 3.0,
            radius: 3.0,
            track: Color::TRANSPARENT,
            track_hover: colors.border.with_alpha(0.35),
            thumb: colors.text_muted.with_alpha(0.42),
            thumb_hover: colors.text_muted.with_alpha(0.68),
            thumb_active: colors.text.with_alpha(0.80),
        }
    }
}

/// Core built-in component default themes bundled inside [`Theme`](crate::Theme).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComponentThemes {
    /// Default styles for buttons.
    pub button: ButtonTheme,
    /// Default styles for text inputs.
    pub text_input: TextInputTheme,
    /// Default styles for overlay scrollbars.
    pub scrollbar: ScrollbarTheme,
}

impl ComponentThemes {
    /// Derive all built-in component themes from Layer 1 foundation tokens.
    pub fn from_tokens(
        colors: &ThemeColors,
        radii: &ThemeRadii,
        typography: &ThemeTypography,
        metrics: &ThemeMetrics,
    ) -> Self {
        Self {
            button: ButtonTheme::from_tokens(colors, radii, typography, metrics),
            text_input: TextInputTheme::from_tokens(colors, radii, typography, metrics),
            scrollbar: ScrollbarTheme::from_tokens(colors),
        }
    }

    /// Whether all layout-affecting component metrics match `other`.
    pub fn layout_eq(&self, other: &Self) -> bool {
        // 覆盖式滚动条不挤占内容布局尺寸, 修改滚动条样式仅触发 PAINT.
        self.button.layout_eq(&other.button) && self.text_input.layout_eq(&other.text_input)
    }
}
