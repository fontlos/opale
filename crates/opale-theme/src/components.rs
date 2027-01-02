//! Layer 2 built-in component default themes ([`ComponentThemes`], [`ButtonTheme`],
//! [`TextInputTheme`], [`ScrollbarTheme`], [`CheckboxTheme`], [`SwitchTheme`],
//! [`SliderTheme`]).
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

/// Size-specific layout metrics for checkboxes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckboxSizeStyle {
    /// Width and height of the checkbox square indicator in logical pixels.
    pub box_size: f64,
    /// Corner radius of the checkbox indicator in logical pixels.
    pub radius: f64,
    /// Horizontal gap between the indicator box and an optional label child.
    pub gap: f64,
    /// Stroke thickness of the checkmark glyph in logical pixels.
    pub check_stroke: f64,
}

impl CheckboxSizeStyle {
    pub(crate) fn layout_eq(&self, other: &Self) -> bool {
        self.box_size == other.box_size && self.gap == other.gap
    }
}

/// Default sizing and colors for checkboxes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckboxTheme {
    /// Compact checkbox metrics (`ControlSize::Sm`).
    pub sm: CheckboxSizeStyle,
    /// Standard checkbox metrics (`ControlSize::Md`).
    pub md: CheckboxSizeStyle,
    /// Prominent checkbox metrics (`ControlSize::Lg`).
    pub lg: CheckboxSizeStyle,
    /// Background fill when unchecked.
    pub unchecked_bg: Color,
    /// Background fill when unchecked and hovered.
    pub unchecked_hover_bg: Color,
    /// Border `(width, color)` when unchecked.
    pub unchecked_border: (f64, Color),
    /// Border `(width, color)` when unchecked and hovered.
    pub unchecked_hover_border: (f64, Color),
    /// Background fill when checked.
    pub checked_bg: Color,
    /// Background fill when checked and hovered.
    pub checked_hover_bg: Color,
    /// Background fill when checked and pressed.
    pub checked_active_bg: Color,
    /// Checkmark stroke color when checked.
    pub checkmark: Color,
    /// Background fill when unchecked and disabled.
    pub disabled_bg: Color,
    /// Background fill when checked and disabled.
    pub disabled_checked_bg: Color,
    /// Border `(width, color)` when disabled.
    pub disabled_border: (f64, Color),
    /// Checkmark stroke color when checked and disabled.
    pub disabled_checkmark: Color,
    /// Focus ring `(width, color)` drawn around the indicator when focused.
    pub focus_ring: (f64, Color),
}

impl CheckboxTheme {
    /// Derive default checkbox metrics and colors from foundation tokens.
    pub fn from_tokens(colors: &ThemeColors, metrics: &ThemeMetrics) -> Self {
        let bw = metrics.border_width;
        let fw = metrics.focus_ring_width;
        Self {
            sm: CheckboxSizeStyle {
                box_size: 16.0,
                radius: 4.0,
                gap: 8.0,
                check_stroke: 1.8,
            },
            md: CheckboxSizeStyle {
                box_size: 18.0,
                radius: 5.0,
                gap: 8.0,
                check_stroke: 2.0,
            },
            lg: CheckboxSizeStyle {
                box_size: 22.0,
                radius: 6.0,
                gap: 10.0,
                check_stroke: 2.4,
            },
            unchecked_bg: colors.surface_elevated,
            unchecked_hover_bg: colors.surface_hover,
            unchecked_border: (bw, colors.border_strong),
            unchecked_hover_border: (bw, colors.primary),
            checked_bg: colors.primary,
            checked_hover_bg: colors.primary_hover,
            checked_active_bg: colors.primary_active,
            checkmark: colors.on_primary,
            disabled_bg: colors.surface_elevated.with_alpha(0.50),
            disabled_checked_bg: colors.surface_elevated.with_alpha(0.70),
            disabled_border: (bw, colors.border),
            disabled_checkmark: colors.text_disabled,
            focus_ring: (fw, colors.focus_ring),
        }
    }

    /// Look up size metrics for `size`.
    pub const fn size_style(&self, size: ControlSize) -> CheckboxSizeStyle {
        match size {
            ControlSize::Sm => self.sm,
            ControlSize::Md => self.md,
            ControlSize::Lg => self.lg,
        }
    }

    pub(crate) fn layout_eq(&self, other: &Self) -> bool {
        self.sm.layout_eq(&other.sm) && self.md.layout_eq(&other.md) && self.lg.layout_eq(&other.lg)
    }
}

/// Size-specific layout metrics for toggle switches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchSizeStyle {
    /// Pill track width in logical pixels.
    pub track_width: f64,
    /// Pill track height in logical pixels.
    pub track_height: f64,
    /// Circular thumb diameter in logical pixels.
    pub thumb_size: f64,
    /// Horizontal gap between the switch track and an optional label child.
    pub gap: f64,
}

impl SwitchSizeStyle {
    pub(crate) fn layout_eq(&self, other: &Self) -> bool {
        self.track_width == other.track_width
            && self.track_height == other.track_height
            && self.gap == other.gap
    }
}

/// Default sizing and colors for toggle switches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchTheme {
    /// Compact switch metrics (`ControlSize::Sm`).
    pub sm: SwitchSizeStyle,
    /// Standard switch metrics (`ControlSize::Md`).
    pub md: SwitchSizeStyle,
    /// Prominent switch metrics (`ControlSize::Lg`).
    pub lg: SwitchSizeStyle,
    /// Track fill when off.
    pub off_track: Color,
    /// Track fill when off and hovered.
    pub off_track_hover: Color,
    /// Border `(width, color)` when off.
    pub off_border: (f64, Color),
    /// Track fill when on.
    pub on_track: Color,
    /// Track fill when on and hovered.
    pub on_track_hover: Color,
    /// Track fill when on and pressed.
    pub on_track_active: Color,
    /// Thumb fill when off.
    pub thumb: Color,
    /// Thumb fill when on.
    pub thumb_on: Color,
    /// Track fill when off and disabled.
    pub disabled_off_track: Color,
    /// Track fill when on and disabled.
    pub disabled_on_track: Color,
    /// Thumb fill when disabled.
    pub disabled_thumb: Color,
    /// Focus ring `(width, color)` drawn around the switch track when focused.
    pub focus_ring: (f64, Color),
}

impl SwitchTheme {
    /// Derive default switch metrics and colors from foundation tokens.
    pub fn from_tokens(colors: &ThemeColors, metrics: &ThemeMetrics) -> Self {
        let bw = metrics.border_width;
        let fw = metrics.focus_ring_width;
        Self {
            sm: SwitchSizeStyle {
                track_width: 32.0,
                track_height: 18.0,
                thumb_size: 14.0,
                gap: 8.0,
            },
            md: SwitchSizeStyle {
                track_width: 40.0,
                track_height: 22.0,
                thumb_size: 18.0,
                gap: 10.0,
            },
            lg: SwitchSizeStyle {
                track_width: 48.0,
                track_height: 26.0,
                thumb_size: 22.0,
                gap: 10.0,
            },
            off_track: colors.surface_elevated,
            off_track_hover: colors.surface_hover,
            off_border: (bw, colors.border_strong),
            on_track: colors.primary,
            on_track_hover: colors.primary_hover,
            on_track_active: colors.primary_active,
            thumb: colors.text_muted,
            thumb_on: colors.on_primary,
            disabled_off_track: colors.surface_elevated.with_alpha(0.50),
            disabled_on_track: colors.surface_elevated.with_alpha(0.70),
            disabled_thumb: colors.text_disabled,
            focus_ring: (fw, colors.focus_ring),
        }
    }

    /// Look up size metrics for `size`.
    pub const fn size_style(&self, size: ControlSize) -> SwitchSizeStyle {
        match size {
            ControlSize::Sm => self.sm,
            ControlSize::Md => self.md,
            ControlSize::Lg => self.lg,
        }
    }

    pub(crate) fn layout_eq(&self, other: &Self) -> bool {
        self.sm.layout_eq(&other.sm) && self.md.layout_eq(&other.md) && self.lg.layout_eq(&other.lg)
    }
}

/// Size-specific layout metrics for horizontal sliders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderSizeStyle {
    /// Rail track height in logical pixels.
    pub track_height: f64,
    /// Circular thumb diameter in logical pixels.
    pub thumb_size: f64,
    /// Minimum interactive hit-target height in logical pixels.
    pub min_height: f64,
}

impl SliderSizeStyle {
    pub(crate) fn layout_eq(&self, other: &Self) -> bool {
        self.thumb_size == other.thumb_size && self.min_height == other.min_height
    }
}

/// Default sizing and colors for horizontal range sliders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderTheme {
    /// Compact slider metrics (`ControlSize::Sm`).
    pub sm: SliderSizeStyle,
    /// Standard slider metrics (`ControlSize::Md`).
    pub md: SliderSizeStyle,
    /// Prominent slider metrics (`ControlSize::Lg`).
    pub lg: SliderSizeStyle,
    /// Default preferred width in logical pixels when unconstrained.
    pub default_width: f64,
    /// Unfilled track rail color.
    pub track: Color,
    /// Active filled track color.
    pub fill: Color,
    /// Active filled track color when hovered.
    pub fill_hover: Color,
    /// Active filled track color while dragging.
    pub fill_active: Color,
    /// Resting thumb fill color.
    pub thumb: Color,
    /// Hovered thumb fill color.
    pub thumb_hover: Color,
    /// Dragging thumb fill color.
    pub thumb_active: Color,
    /// Thumb border `(width, color)`.
    pub thumb_border: (f64, Color),
    /// Unfilled track color when disabled.
    pub disabled_track: Color,
    /// Filled track color when disabled.
    pub disabled_fill: Color,
    /// Thumb fill color when disabled.
    pub disabled_thumb: Color,
    /// Focus ring `(width, color)` drawn around the thumb when focused.
    pub focus_ring: (f64, Color),
}

impl SliderTheme {
    /// Derive default slider metrics and colors from foundation tokens.
    pub fn from_tokens(colors: &ThemeColors, metrics: &ThemeMetrics) -> Self {
        let fw = metrics.focus_ring_width;
        Self {
            sm: SliderSizeStyle {
                track_height: 4.0,
                thumb_size: 14.0,
                min_height: 22.0,
            },
            md: SliderSizeStyle {
                track_height: 5.0,
                thumb_size: 18.0,
                min_height: 28.0,
            },
            lg: SliderSizeStyle {
                track_height: 6.0,
                thumb_size: 22.0,
                min_height: 34.0,
            },
            default_width: 180.0,
            track: colors.surface_elevated,
            fill: colors.primary,
            fill_hover: colors.primary_hover,
            fill_active: colors.primary_active,
            thumb: colors.surface,
            thumb_hover: colors.surface,
            thumb_active: colors.surface,
            thumb_border: (2.0, colors.primary),
            disabled_track: colors.surface_elevated.with_alpha(0.50),
            disabled_fill: colors.border_strong.with_alpha(0.65),
            disabled_thumb: colors.surface_elevated,
            focus_ring: (fw, colors.focus_ring),
        }
    }

    /// Look up size metrics for `size`.
    pub const fn size_style(&self, size: ControlSize) -> SliderSizeStyle {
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

/// Core built-in component default themes bundled inside [`Theme`](crate::Theme).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComponentThemes {
    /// Default styles for buttons.
    pub button: ButtonTheme,
    /// Default styles for text inputs.
    pub text_input: TextInputTheme,
    /// Default styles for overlay scrollbars.
    pub scrollbar: ScrollbarTheme,
    /// Default styles for checkboxes.
    pub checkbox: CheckboxTheme,
    /// Default styles for toggle switches.
    pub switch: SwitchTheme,
    /// Default styles for range sliders.
    pub slider: SliderTheme,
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
            checkbox: CheckboxTheme::from_tokens(colors, metrics),
            switch: SwitchTheme::from_tokens(colors, metrics),
            slider: SliderTheme::from_tokens(colors, metrics),
        }
    }

    /// Whether all layout-affecting component metrics match `other`.
    pub fn layout_eq(&self, other: &Self) -> bool {
        // 覆盖式滚动条不挤占内容布局尺寸, 修改滚动条样式仅触发 PAINT.
        self.button.layout_eq(&other.button)
            && self.text_input.layout_eq(&other.text_input)
            && self.checkbox.layout_eq(&other.checkbox)
            && self.switch.layout_eq(&other.switch)
            && self.slider.layout_eq(&other.slider)
    }
}
