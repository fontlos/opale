//! Top-level layered [`Theme`] bundle, built-in presets, incremental derivation,
//! and paint-vs-layout [`ThemeDiff`] classification.

use opale_scene::color::{hex, rgba};

use crate::components::ComponentThemes;
use crate::extension::{ThemeExtension, ThemeExtensions};
use crate::tokens::{
    ColorSpec, ColorToken, Elevation, ShadowSpec, ThemeColors, ThemeMetrics, ThemeRadii,
    ThemeShadows, ThemeSpacing, ThemeTypography,
};

/// Pipeline invalidation facets affected by transitioning between two [`Theme`] instances.
///
/// Used by scoped theme stores to issue a single subtree-wide `PAINT` invalidation
/// for color/shadow switches (e.g. dark <-> light) and `LAYOUT | PAINT` only when
/// spacing, typography, or layout-affecting component metrics actually changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ThemeDiff {
    /// Visual properties (colors, borders, radii, shadows) changed; repaint is required.
    pub paint: bool,
    /// Layout-affecting metrics (spacing, typography, control padding/height) changed.
    pub layout: bool,
}

impl ThemeDiff {
    /// No observable visual or layout difference.
    pub const NONE: Self = Self {
        paint: false,
        layout: false,
    };

    /// Whether neither paint nor layout needs invalidation.
    pub const fn is_empty(self) -> bool {
        !self.paint && !self.layout
    }

    /// Combine two diffs by bitwise OR on each facet.
    pub const fn union(self, other: Self) -> Self {
        Self {
            paint: self.paint || other.paint,
            layout: self.layout || other.layout,
        }
    }
}

/// Complete three-layer theme bundle for Opale applications and component libraries.
///
/// 1. **Foundation tokens**: `is_dark`, `colors`, `spacing`, `radii`, `typography`,
///    `shadows`, `metrics`.
/// 2. **Core component themes**: `components` ([`ComponentThemes`]), derived
///    automatically from foundation tokens and freely customizable.
/// 3. **Open extensions**: type-safe [`ThemeExtension`] slots for upper-layer
///    component libraries.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Whether this theme targets dark surfaces.
    pub is_dark: bool,
    /// Semantic color tokens.
    pub colors: ThemeColors,
    /// Spacing scale in logical pixels.
    pub spacing: ThemeSpacing,
    /// Corner radius scale in logical pixels.
    pub radii: ThemeRadii,
    /// Typography families and semantic role styles.
    pub typography: ThemeTypography,
    /// Elevation drop-shadow presets.
    pub shadows: ThemeShadows,
    /// Shared structural chrome metrics (border/focus widths, disabled opacity).
    pub metrics: ThemeMetrics,
    /// Built-in component default themes.
    pub components: ComponentThemes,
    extensions: ThemeExtensions,
}

impl Theme {
    /// Build a complete [`Theme`] from foundation tokens, deriving `shadows` and `components`.
    pub fn from_tokens(
        is_dark: bool,
        colors: ThemeColors,
        spacing: ThemeSpacing,
        radii: ThemeRadii,
        typography: ThemeTypography,
        metrics: ThemeMetrics,
    ) -> Self {
        let shadows = ThemeShadows::from_shadow_color(colors.shadow);
        let components = ComponentThemes::from_tokens(&colors, &radii, &typography, &metrics);
        Self {
            is_dark,
            colors,
            spacing,
            radii,
            typography,
            shadows,
            metrics,
            components,
            extensions: ThemeExtensions::new(),
        }
    }

    /// Built-in dark theme (Catppuccin Mocha-inspired palette).
    pub fn dark() -> Self {
        let colors = ThemeColors {
            backdrop: hex(0x181825),
            surface: hex(0x1e1e2e),
            surface_elevated: hex(0x2a2b3c),
            surface_hover: hex(0x36384d),
            surface_active: hex(0x45475a),
            text: hex(0xcdd6f4),
            text_muted: hex(0x7f849c),
            text_disabled: hex(0x6c7086),
            on_primary: hex(0x11111b),
            on_danger: hex(0x11111b),
            primary: hex(0x89b4fa),
            primary_hover: hex(0xa6c8ff),
            primary_active: hex(0x74a0ec),
            success: hex(0xa6e3a1),
            warning: hex(0xf9e2af),
            danger: hex(0xf38ba8),
            danger_hover: hex(0xf7a4bc),
            danger_active: hex(0xd97390),
            border: hex(0x313244),
            border_strong: hex(0x45475a),
            focus_ring: hex(0x89b4fa),
            caret: hex(0x89b4fa),
            selection: rgba(137, 180, 250, 0.30),
            shadow: rgba(0, 0, 0, 0.36),
        };
        Self::from_tokens(
            true,
            colors,
            ThemeSpacing::default(),
            ThemeRadii::default(),
            ThemeTypography::default(),
            ThemeMetrics::default(),
        )
    }

    /// Built-in light theme (high-contrast Catppuccin Latte-inspired palette).
    pub fn light() -> Self {
        let colors = ThemeColors {
            backdrop: hex(0xeff1f5),
            surface: hex(0xffffff),
            surface_elevated: hex(0xe6e9ef),
            surface_hover: hex(0xdce0e8),
            surface_active: hex(0xccd0da),
            text: hex(0x4c4f69),
            text_muted: hex(0x6c6f85),
            text_disabled: hex(0x8c8fa1),
            on_primary: hex(0xffffff),
            on_danger: hex(0xffffff),
            primary: hex(0x1e66f5),
            primary_hover: hex(0x3478ff),
            primary_active: hex(0x1752cc),
            success: hex(0x40a02b),
            warning: hex(0xdf8e1d),
            danger: hex(0xd20f39),
            danger_hover: hex(0xe52950),
            danger_active: hex(0xb50c30),
            border: hex(0xdce0e8),
            border_strong: hex(0xbcc0cc),
            focus_ring: hex(0x1e66f5),
            caret: hex(0x1e66f5),
            selection: rgba(30, 102, 245, 0.22),
            shadow: rgba(17, 24, 39, 0.12),
        };
        Self::from_tokens(
            false,
            colors,
            ThemeSpacing::default(),
            ThemeRadii::default(),
            ThemeTypography::default(),
            ThemeMetrics::default(),
        )
    }

    /// Select [`Theme::dark`] when `dark` is `true`, otherwise [`Theme::light`].
    pub fn for_dark(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }

    /// Recompute derived `shadows` and `components` from the current foundation tokens.
    pub fn sync_derived(&mut self) {
        self.shadows = ThemeShadows::from_shadow_color(self.colors.shadow);
        self.components = ComponentThemes::from_tokens(
            &self.colors,
            &self.radii,
            &self.typography,
            &self.metrics,
        );
    }

    /// Clone this theme, apply a partial mutation `mutate`, and automatically cascade
    /// foundation-token changes into `shadows` and `components` unless the closure
    /// customized them directly.
    pub fn derive(&self, mutate: impl FnOnce(&mut Self)) -> Self {
        let mut next = self.clone();
        mutate(&mut next);

        let foundation_changed = next.colors != self.colors
            || next.radii != self.radii
            || next.typography != self.typography
            || next.metrics != self.metrics;

        // 仅当调用方修改了基础 Token 且未直接改动 shadows / components 时自动级联派生,
        // 既避免改了 primary 色后按钮不联动, 又不会覆盖用户显式手调的组件主题.
        if next.shadows == self.shadows && next.colors.shadow != self.colors.shadow {
            next.shadows = ThemeShadows::from_shadow_color(next.colors.shadow);
        }
        if foundation_changed && next.components == self.components {
            next.components = ComponentThemes::from_tokens(
                &next.colors,
                &next.radii,
                &next.typography,
                &next.metrics,
            );
        }
        next
    }

    /// Resolve a [`ColorSpec`] against [`Theme::colors`].
    pub fn resolve_color(&self, spec: impl Into<ColorSpec>) -> opale_scene::Color {
        spec.into().resolve(&self.colors)
    }

    /// Look up a semantic [`ColorToken`] directly.
    pub const fn color(&self, token: ColorToken) -> opale_scene::Color {
        self.colors.get(token)
    }

    /// Resolve a [`ShadowSpec`] against [`Theme::shadows`].
    pub fn resolve_shadow(&self, spec: impl Into<ShadowSpec>) -> Option<opale_scene::BoxShadow> {
        spec.into().resolve(&self.shadows)
    }

    /// Look up a semantic [`Elevation`] preset directly.
    pub const fn shadow(&self, elevation: Elevation) -> Option<opale_scene::BoxShadow> {
        self.shadows.get(elevation)
    }

    /// Register or replace a custom [`ThemeExtension`] override in place.
    pub fn set_extension<E: ThemeExtension>(&mut self, ext: E) {
        self.extensions.set(ext);
    }

    /// Builder-style helper attaching a custom [`ThemeExtension`] override.
    pub fn with_extension<E: ThemeExtension>(mut self, ext: E) -> Self {
        self.extensions.set(ext);
        self
    }

    /// Remove an explicit [`ThemeExtension`] override so lookups fall back to `E::from_theme`.
    pub fn remove_extension<E: ThemeExtension>(&mut self) -> bool {
        self.extensions.remove::<E>()
    }

    /// Borrow an explicitly registered [`ThemeExtension`] of type `E`, if present.
    pub fn extension<E: ThemeExtension>(&self) -> Option<&E> {
        self.extensions.get::<E>()
    }

    /// Resolve a [`ThemeExtension`] of type `E`: returns the registered override if set,
    /// otherwise derives defaults from this theme via [`ThemeExtension::from_theme`].
    pub fn resolve_extension<E: ThemeExtension>(&self) -> E {
        self.extensions
            .get::<E>()
            .cloned()
            .unwrap_or_else(|| E::from_theme(self))
    }

    /// Borrow the underlying [`ThemeExtensions`] registry.
    pub const fn extensions(&self) -> &ThemeExtensions {
        &self.extensions
    }

    /// Classify whether transitioning from `self` to `other` invalidates paint only
    /// or both layout and paint.
    pub fn diff(&self, other: &Self) -> ThemeDiff {
        let ext_diff = self.extensions.diff(&other.extensions);
        let layout = ext_diff.layout
            || self.spacing != other.spacing
            || self.typography != other.typography
            || !self.components.layout_eq(&other.components);
        let paint = layout
            || ext_diff.paint
            || self.is_dark != other.is_dark
            || self.colors != other.colors
            || self.radii != other.radii
            || self.shadows != other.shadows
            || self.metrics != other.metrics
            || self.components != other.components;
        ThemeDiff { paint, layout }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

#[cfg(test)]
mod tests {
    use opale_core::layout::EdgeInsets;
    use opale_scene::Color;

    use super::*;
    use crate::{ButtonVariant, ControlSize, ControlState, TextRole};

    #[test]
    fn dark_to_light_diff_is_paint_only_and_zero_layout() {
        let dark = Theme::dark();
        let light = Theme::light();

        assert_eq!(dark.diff(&dark), ThemeDiff::NONE);
        let diff = dark.diff(&light);
        assert!(diff.paint);
        assert!(!diff.layout);
    }

    #[test]
    fn metric_or_typography_changes_report_layout_diff() {
        let base = Theme::dark();

        let padded = base.derive(|t| {
            t.components.button.md.padding = EdgeInsets::symmetric(24.0, 12.0);
        });
        assert_eq!(
            base.diff(&padded),
            ThemeDiff {
                paint: true,
                layout: true
            }
        );

        let scaled_text = base.derive(|t| {
            t.typography.body.font_size = 16.0;
        });
        assert_eq!(
            base.diff(&scaled_text),
            ThemeDiff {
                paint: true,
                layout: true
            }
        );

        // 仅修改圆角/背景色属于纯绘制变更, 不触发布局.
        let rounded_only = base.derive(|t| {
            t.components.button.md.radius = 2.0;
        });
        assert_eq!(
            base.diff(&rounded_only),
            ThemeDiff {
                paint: true,
                layout: false
            }
        );
    }

    #[test]
    fn derive_cascades_foundation_colors_unless_components_overridden() {
        let accent = hex(0x00cc88);
        let brand = Theme::dark().derive(|t| {
            t.colors.primary = accent;
        });
        assert_eq!(brand.color(ColorToken::Primary), accent);
        assert_eq!(
            brand
                .components
                .button
                .resolve(ButtonVariant::Primary, ControlState::Normal)
                .background,
            accent
        );

        // 显式覆写组件背景时保留自定义值, 不被自动派生覆盖.
        let custom_btn_bg = hex(0xff6600);
        let custom = Theme::dark().derive(|t| {
            t.colors.primary = accent;
            t.components.button.primary.normal.background = custom_btn_bg;
        });
        assert_eq!(
            custom
                .components
                .button
                .resolve(ButtonVariant::Primary, ControlState::Normal)
                .background,
            custom_btn_bg
        );
    }

    #[test]
    fn color_spec_and_shadow_spec_resolve_tokens_and_alpha() {
        let mut theme = Theme::dark();
        assert_eq!(theme.colors[ColorToken::Primary], theme.colors.primary);

        let replacement = hex(0x123456);
        theme.colors[ColorToken::Primary] = replacement;
        assert_eq!(theme.resolve_color(ColorToken::Primary), replacement);
        assert_eq!(
            theme.resolve_color(ColorToken::Primary.alpha(0.5)),
            replacement.multiply_alpha(0.5)
        );
        assert!(!ColorSpec::from(Color::WHITE).is_themed());
        assert!(ColorSpec::from(ColorToken::Surface).is_themed());

        assert!(theme.resolve_shadow(Elevation::None).is_none());
        assert_eq!(theme.resolve_shadow(Elevation::Lg), Some(theme.shadows.lg));
        assert_eq!(
            theme.typography.text_style(TextRole::Body).font_size,
            theme.typography.body.font_size
        );
        assert!(
            theme
                .components
                .button
                .size_style(ControlSize::Sm)
                .min_height
                < theme
                    .components
                    .button
                    .size_style(ControlSize::Lg)
                    .min_height
        );
    }

    #[test]
    fn theme_extension_derives_defaults_and_participates_in_diff() {
        #[derive(Clone, Debug, PartialEq)]
        struct SidebarTheme {
            width: f64,
            background: Color,
        }

        impl ThemeExtension for SidebarTheme {
            fn from_theme(theme: &Theme) -> Self {
                Self {
                    width: 240.0,
                    background: theme.colors.surface,
                }
            }

            fn layout_affected(&self, other: &Self) -> bool {
                self.width != other.width
            }
        }

        let dark = Theme::dark();
        let light = Theme::light();

        // 未注册时自动按当前 Theme 基础 Token 派生, 自动适配深/浅色.
        assert_eq!(
            dark.resolve_extension::<SidebarTheme>().background,
            dark.colors.surface
        );
        assert_eq!(
            light.resolve_extension::<SidebarTheme>().background,
            light.colors.surface
        );

        let with_custom_a = dark.clone().with_extension(SidebarTheme {
            width: 240.0,
            background: hex(0x111111),
        });
        let with_custom_b = dark.clone().with_extension(SidebarTheme {
            width: 240.0,
            background: hex(0x222222),
        });
        let with_wider = dark.clone().with_extension(SidebarTheme {
            width: 300.0,
            background: hex(0x222222),
        });

        // 仅扩展颜色改变 -> PAINT-only.
        assert_eq!(
            with_custom_a.diff(&with_custom_b),
            ThemeDiff {
                paint: true,
                layout: false
            }
        );
        // 扩展宽度改变 -> LAYOUT | PAINT.
        assert_eq!(
            with_custom_b.diff(&with_wider),
            ThemeDiff {
                paint: true,
                layout: true
            }
        );

        let mut removed = with_wider;
        assert!(removed.remove_extension::<SidebarTheme>());
        assert!(removed.extension::<SidebarTheme>().is_none());
        assert_eq!(removed, dark);
    }

    #[test]
    fn control_state_precedence_and_theme_colors_layout_invariant() {
        assert_eq!(
            ControlState::resolve(true, true, true, true),
            ControlState::Disabled
        );
        assert_eq!(
            ControlState::resolve(false, true, true, true),
            ControlState::Active
        );
        assert_eq!(
            ControlState::resolve(false, false, true, true),
            ControlState::Hover
        );
        assert_eq!(
            ControlState::resolve(false, false, false, true),
            ControlState::Focus
        );
        assert_eq!(
            ControlState::resolve(false, false, false, false),
            ControlState::Normal
        );
        // 校验 ThemeColors 的扁平定长 Color 布局与 ColorToken::COUNT 严格一致.
        assert_eq!(
            std::mem::size_of::<ThemeColors>(),
            ColorToken::COUNT * std::mem::size_of::<Color>()
        );
    }
}
