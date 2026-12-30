//! Reactive [`Theme`] design tokens, [`ControlState`], and scoped context providers
//! (`theme_provider`, `use_theme`, `use_disabled`).

use std::cell::Cell;
use std::rc::Rc;

use opale_core::NodeId;
use opale_reactive::{ReadSignal, ScopeId, Signal, batch, current_scope, use_context};
use opale_scene::color::{Color, hex, rgba};

use crate::mount::{MountCx, View};
use crate::prop::{IntoProp, Prop};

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

/// Semantic color tokens exposed by [`Theme`].
#[derive(Clone, Copy, Debug, PartialEq)]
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

/// Default corner radius scale exposed by [`Theme`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeRadii {
    /// Small radius (tags, compact controls).
    pub sm: f64,
    /// Medium radius (inputs, standard controls).
    pub md: f64,
    /// Large radius (buttons, list items).
    pub lg: f64,
    /// Extra-large radius (cards, panels).
    pub xl: f64,
}

/// Default typography size scale exposed by [`Theme`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeTypography {
    /// Caption / badge font size in logical pixels.
    pub caption: f32,
    /// Standard body / control font size in logical pixels.
    pub body: f32,
    /// Section heading font size in logical pixels.
    pub heading: f32,
}

/// Reactive theme token bundle providing consistent colors, radii, and typography.
///
/// Retrieve the nearest active theme inside any view or reactive closure via [`use_theme`],
/// or override a subtree's theme without rebuilding views via [`theme_provider`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// Whether this theme targets dark surfaces.
    pub is_dark: bool,
    /// Semantic color tokens.
    pub colors: ThemeColors,
    /// Corner radius scale in logical pixels.
    pub radii: ThemeRadii,
    /// Typography size scale in logical pixels.
    pub typography: ThemeTypography,
}

impl Theme {
    /// Built-in dark theme (Catppuccin Mocha-inspired palette).
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            colors: ThemeColors {
                backdrop: hex(0x181825),
                surface: hex(0x1e1e2e),
                surface_elevated: hex(0x2a2b3c),
                surface_hover: hex(0x36384d),
                surface_active: hex(0x45475a),
                text: hex(0xcdd6f4),
                text_muted: hex(0x7f849c),
                text_disabled: hex(0x6c7086),
                on_primary: hex(0x11111b),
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
            },
            radii: ThemeRadii {
                sm: 8.0,
                md: 10.0,
                lg: 12.0,
                xl: 20.0,
            },
            typography: ThemeTypography {
                caption: 12.0,
                body: 14.0,
                heading: 18.0,
            },
        }
    }

    /// Built-in light theme (high-contrast Catppuccin Latte-inspired palette).
    pub fn light() -> Self {
        Self {
            is_dark: false,
            colors: ThemeColors {
                backdrop: hex(0xeff1f5),
                surface: hex(0xffffff),
                surface_elevated: hex(0xe6e9ef),
                surface_hover: hex(0xdce0e8),
                surface_active: hex(0xccd0da),
                text: hex(0x4c4f69),
                text_muted: hex(0x6c6f85),
                text_disabled: hex(0x8c8fa1),
                on_primary: hex(0xffffff),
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
            },
            radii: ThemeRadii {
                sm: 8.0,
                md: 10.0,
                lg: 12.0,
                xl: 20.0,
            },
            typography: ThemeTypography {
                caption: 12.0,
                body: 14.0,
                heading: 18.0,
            },
        }
    }

    /// Select [`Theme::dark`] when `dark` is `true`, otherwise [`Theme::light`].
    pub fn for_dark(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

// 私有 newtype 隔离上下文 TypeId, 避免与用户自定义的 ReadSignal<Theme>/ReadSignal<bool> 冲突.
#[derive(Clone, Copy)]
struct ThemeContext(ReadSignal<Theme>);

#[derive(Clone)]
struct ThemeControllerContext(ThemeController);

#[derive(Clone, Copy)]
pub(crate) struct DisabledContext(pub(crate) ReadSignal<bool>);

#[derive(Clone, Copy)]
pub(crate) struct ForegroundContext(pub(crate) ReadSignal<Color>);

#[derive(Clone, Copy, Debug)]
struct ControllerFlags {
    custom: bool,
    os_is_dark: bool,
}

/// Controller handle for updating the active root [`Theme`] and [`ThemeMode`] at runtime.
///
/// Provided automatically on the root scope by [`App`](crate::App) and retrieved anywhere
/// in the tree via [`use_theme_controller`]. Updating the root theme triggers `PAINT`-only
/// patches without wrapping the root view in [`theme_provider`] or rebuilding the UI tree.
#[derive(Clone)]
pub struct ThemeController {
    theme: Signal<Theme>,
    mode: Signal<ThemeMode>,
    flags: Rc<Cell<ControllerFlags>>,
}

impl std::fmt::Debug for ThemeController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let flags = self.flags.get();
        f.debug_struct("ThemeController")
            .field("custom", &flags.custom)
            .field("os_is_dark", &flags.os_is_dark)
            .finish()
    }
}

impl ThemeController {
    pub(crate) fn new_on_scope(scope: ScopeId) -> Self {
        let theme = scope.create_signal(Theme::dark());
        let mode = scope.create_signal(ThemeMode::Dark);
        let controller = Self {
            theme,
            mode,
            flags: Rc::new(Cell::new(ControllerFlags {
                custom: false,
                os_is_dark: true,
            })),
        };
        provide_theme_on_scope(scope, theme.read_only());
        scope.provide_context(ThemeControllerContext(controller.clone()));
        controller
    }

    /// Read-only reactive handle to the controlled root [`Theme`].
    pub fn theme(&self) -> ReadSignal<Theme> {
        self.theme.read_only()
    }

    /// Read-only reactive handle to the active [`ThemeMode`].
    pub fn mode(&self) -> ReadSignal<ThemeMode> {
        self.mode.read_only()
    }

    /// Switch the root theme mode (`Dark`, `Light`, or `System` following OS appearance).
    pub fn set_mode(&self, mode: ThemeMode) {
        let mut flags = self.flags.get();
        flags.custom = false;
        self.flags.set(flags);
        let next_theme = match mode {
            ThemeMode::Dark => Theme::dark(),
            ThemeMode::Light => Theme::light(),
            ThemeMode::System => Theme::for_dark(flags.os_is_dark),
        };
        batch(|| {
            let mut mode_sig = self.mode;
            let mut theme_sig = self.theme;
            mode_sig.set_if_changed(mode);
            theme_sig.set_if_changed(next_theme);
        });
    }

    /// Apply an explicit custom [`Theme`] (disabling automatic OS dark/light overrides).
    pub fn set_theme(&self, theme: Theme) {
        let mut flags = self.flags.get();
        flags.custom = true;
        self.flags.set(flags);
        let next_mode = if theme.is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        batch(|| {
            let mut mode_sig = self.mode;
            let mut theme_sig = self.theme;
            mode_sig.set_if_changed(next_mode);
            theme_sig.set_if_changed(theme);
        });
    }

    /// Toggle between the built-in dark and light themes.
    pub fn toggle(&self) {
        let is_dark = self.theme.with_untracked(|t| t.is_dark);
        self.set_mode(if is_dark {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        });
    }

    pub(crate) fn apply_system_appearance(&self, dark: bool) {
        let mut flags = self.flags.get();
        flags.os_is_dark = dark;
        self.flags.set(flags);
        if !flags.custom && self.mode.get_untracked() == ThemeMode::System {
            let mut theme_sig = self.theme;
            theme_sig.set_if_changed(Theme::for_dark(dark));
        }
    }
}

pub(crate) fn use_foreground() -> Option<ReadSignal<Color>> {
    use_context::<ForegroundContext>().map(|ctx| ctx.0)
}

pub(crate) fn provide_theme_on_scope(scope: ScopeId, theme: ReadSignal<Theme>) {
    scope.provide_context(ThemeContext(theme));
}

pub(crate) fn ensure_default_theme_on_scope(scope: ScopeId) {
    if scope.use_context::<ThemeContext>().is_none() {
        let _ = ThemeController::new_on_scope(scope);
    }
}

/// Retrieve the nearest active reactive [`Theme`] from the current scope chain.
///
/// Inside an [`App`](crate::App) or [`mount_root_view`](crate::engine::mount_root_view)
/// tree, this returns the root or nearest [`theme_provider`] signal without allocating.
/// Outside an initialized root theme, it falls back cleanly to [`Theme::dark`].
pub fn use_theme() -> ReadSignal<Theme> {
    if let Some(ctx) = use_context::<ThemeContext>() {
        return ctx.0;
    }
    ThemeController::new_on_scope(current_scope()).theme()
}

/// Retrieve the root [`ThemeController`] provided by [`App`](crate::App) or
/// [`mount_root_view`](crate::engine::mount_root_view).
///
/// Use this to switch the global theme (`toggle`, `set_mode`, `set_theme`) from any
/// descendant callback without wrapping the root view in [`theme_provider`].
pub fn use_theme_controller() -> ThemeController {
    if let Some(ctx) = use_context::<ThemeControllerContext>() {
        return ctx.0;
    }
    ThemeController::new_on_scope(current_scope())
}

/// Retrieve the nearest ancestor/self reactive disabled signal provided by
/// [`ViewExt::disabled`](crate::ViewExt::disabled), if any.
///
/// Returns `None` when no ancestor applies `.disabled(...)`, avoiding unnecessary
/// reactive subscriptions on enabled subtrees.
pub fn use_disabled() -> Option<ReadSignal<bool>> {
    use_context::<DisabledContext>().map(|ctx| ctx.0)
}

/// Provide a static or reactive [`Theme`] override to `child` and all its descendants
/// without adding any wrapper node to [`UiTree`](opale_core::UiTree).
///
/// `child` is invoked lazily inside the provider's child [`ScopeId`], so calling
/// [`use_theme`] directly at the top of `child` immediately observes the overridden theme.
/// Switching a reactive theme updates only subscribed `PAINT` properties with zero
/// view-tree reconstruction.
pub fn theme_provider<V: View>(
    theme: impl IntoProp<Theme>,
    child: impl FnOnce() -> V + 'static,
) -> impl View {
    ThemeProvider {
        theme: theme.into_prop(),
        child,
    }
}

struct ThemeProvider<F> {
    theme: Prop<Theme>,
    child: F,
}

impl<V, F> View for ThemeProvider<F>
where
    V: View,
    F: FnOnce() -> V + 'static,
{
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let child_scope = cx.scope().child();
        let theme_read = match self.theme {
            Prop::Static(theme) => child_scope.create_signal(theme).read_only(),
            Prop::Reactive(getter) => child_scope.create_memo(getter).read_only(),
        };

        provide_theme_on_scope(child_scope, theme_read);
        // 零额外 UiTree 节点: 在注入主题后的子作用域内延迟构造并挂载 child, 确保顶层 use_theme() 立即命中.
        let child_view = child_scope.run(self.child);
        cx.mount_in_scope(child_scope, child_view)
    }
}
