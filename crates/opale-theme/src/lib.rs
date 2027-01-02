//! Pure-data layered theme system for Opale.
//!
//! `opale-theme` is intentionally free of reactive runtime, host, and renderer
//! dependencies so theme preset crates and upper-layer component libraries can
//! share a single strongly typed design-token contract:
//!
//! 1. **Foundation tokens**: [`ThemeColors`] ([`ColorToken`] / [`ColorSpec`]),
//!    [`ThemeSpacing`], [`ThemeRadii`], [`ThemeTypography`] ([`TextRole`]),
//!    [`ThemeShadows`] ([`Elevation`] / [`ShadowSpec`]), [`ThemeMetrics`],
//!    [`ControlState`], [`ControlSize`], and [`ThemeMode`].
//! 2. **Core component themes**: [`ComponentThemes`] ([`ButtonTheme`],
//!    [`TextInputTheme`], [`ScrollbarTheme`], [`CheckboxTheme`], [`SwitchTheme`],
//!    [`SliderTheme`]), derived automatically from foundation tokens and
//!    overridable per theme or subtree.
//! 3. **Open extensions**: [`ThemeExtension`] and [`ThemeExtensions`] allowing
//!    higher-level component libraries to attach custom component themes that
//!    automatically adapt to dark/light changes and participate in [`ThemeDiff`].

mod components;
mod extension;
mod theme;
mod tokens;

pub use components::{
    ButtonSizeStyle, ButtonStateStyle, ButtonTheme, ButtonVariant, ButtonVariantPalette,
    CheckboxSizeStyle, CheckboxTheme, ComponentThemes, ScrollbarTheme, SliderSizeStyle,
    SliderTheme, SwitchSizeStyle, SwitchTheme, TextInputSizeStyle, TextInputTheme,
};
pub use extension::{ThemeExtension, ThemeExtensions};
pub use theme::{Theme, ThemeDiff};
pub use tokens::{
    ColorSpec, ColorToken, ControlSize, ControlState, Elevation, LinearGradient, ShadowSpec,
    TextRole, TextRoleStyle, ThemeColors, ThemeMetrics, ThemeMode, ThemeRadii, ThemeShadows,
    ThemeSpacing, ThemeTypography,
};
