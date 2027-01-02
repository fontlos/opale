//! Scoped zero-effect theme store, [`ThemeController`], [`theme_provider`],
//! [`theme_override`], and context hooks (`use_theme`, `use_theme_controller`,
//! `use_disabled`) wired over [`opale_theme`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use opale_core::NodeId;
use opale_core::tree::DirtyFlags;
use opale_reactive::{ReadSignal, ScopeId, Signal, batch, current_scope, use_context};
use opale_scene::Color;
pub use opale_theme::{
    ButtonSizeStyle, ButtonStateStyle, ButtonTheme, ButtonVariant, ButtonVariantPalette,
    CheckboxSizeStyle, CheckboxTheme, ColorSpec, ColorToken, ComponentThemes, ControlSize,
    ControlState, Elevation, LinearGradient, ScrollbarTheme, ShadowSpec, SliderSizeStyle,
    SliderTheme, SwitchSizeStyle, SwitchTheme, TextInputSizeStyle, TextInputTheme, TextRole,
    TextRoleStyle, Theme, ThemeColors, ThemeDiff, ThemeExtension, ThemeExtensions, ThemeMetrics,
    ThemeMode, ThemeRadii, ThemeShadows, ThemeSpacing, ThemeTypography,
};

use crate::mount::{MountCx, View};
use crate::prop::{IntoProp, Prop};

struct ThemeStoreInner {
    theme: Rc<Theme>,
    layout_version: u64,
}

/// Lightweight shared handle to the active scoped [`Theme`] read directly during
/// `Widget::layout` and `Widget::paint` with zero per-widget reactive effects.
#[derive(Clone)]
pub(crate) struct ThemeStore {
    inner: Rc<RefCell<ThemeStoreInner>>,
    signal: ReadSignal<Theme>,
}

impl ThemeStore {
    fn new(initial: Theme, signal: ReadSignal<Theme>) -> Self {
        Self {
            inner: Rc::new(RefCell::new(ThemeStoreInner {
                theme: Rc::new(initial),
                layout_version: 0,
            })),
            signal,
        }
    }

    /// Borrow the active [`Theme`] without registering any reactive dependency.
    pub(crate) fn with<R>(&self, f: impl FnOnce(&Theme) -> R) -> R {
        let guard = self.inner.borrow();
        f(&guard.theme)
    }

    /// Monotonic counter incremented only when layout-affecting theme metrics change.
    pub(crate) fn layout_version(&self) -> u64 {
        self.inner.borrow().layout_version
    }

    /// Reactive read handle for scope-level invalidation and explicit `use_theme()` callers.
    pub(crate) const fn signal(&self) -> ReadSignal<Theme> {
        self.signal
    }

    /// Replace the stored theme and return the classified [`ThemeDiff`].
    pub(crate) fn apply(&self, next: Theme) -> ThemeDiff {
        let mut guard = self.inner.borrow_mut();
        let diff = guard.theme.diff(&next);
        if diff.is_empty() {
            return ThemeDiff::NONE;
        }
        guard.theme = Rc::new(next);
        if diff.layout {
            guard.layout_version = guard.layout_version.wrapping_add(1);
        }
        diff
    }
}

// 私有 newtype 隔离上下文 TypeId, 避免与用户自定义的上下文类型冲突.
#[derive(Clone)]
struct ThemeStoreContext(ThemeStore);

#[derive(Clone)]
struct ThemeControllerContext(ThemeController);

#[derive(Clone, Copy)]
pub(crate) struct DisabledContext(pub(crate) ReadSignal<bool>);

#[derive(Clone, Copy)]
pub(crate) enum ForegroundRole {
    Button(ButtonVariant),
}

impl ForegroundRole {
    pub(crate) fn resolve(self, theme: &Theme) -> Color {
        match self {
            Self::Button(variant) => {
                theme
                    .components
                    .button
                    .resolve(variant, ControlState::Normal)
                    .foreground
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ForegroundContext(pub(crate) ForegroundRole);

#[derive(Clone, Copy)]
pub(crate) struct ButtonTextContext(pub(crate) ControlSize);

#[derive(Clone, Copy, Debug)]
struct ControllerFlags {
    custom: bool,
    os_is_dark: bool,
}

/// Controller handle for updating the active root [`Theme`] and [`ThemeMode`] at runtime.
///
/// Installed on the root scope via [`ThemeController::new_on_scope`] (automatically by
/// `opale::App` or [`mount_root_view`](crate::mount::mount_root_view)) and retrieved
/// anywhere in the tree via [`use_theme_controller`]. Updating the root theme triggers a
/// single subtree invalidation (`PAINT`-only for color/shadow switches, `LAYOUT | PAINT`
/// for typography/spacing changes) without rebuilding the UI tree.
#[derive(Clone)]
pub struct ThemeController {
    store: ThemeStore,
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
    /// Install a root [`ThemeController`] and its backing theme store on `scope`.
    pub fn new_on_scope(scope: ScopeId) -> Self {
        let initial = Theme::dark();
        let theme = scope.create_signal(initial.clone());
        let mode = scope.create_signal(ThemeMode::Dark);
        let store = ThemeStore::new(initial, theme.read_only());
        let controller = Self {
            store: store.clone(),
            theme,
            mode,
            flags: Rc::new(Cell::new(ControllerFlags {
                custom: false,
                os_is_dark: true,
            })),
        };
        provide_theme_store_on_scope(scope, store);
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

    /// Current root backdrop color suitable as the default window clear color.
    pub fn backdrop_color(&self) -> Color {
        self.store.with(|t| t.colors.backdrop)
    }

    fn commit_theme(&self, next_mode: ThemeMode, next_theme: Theme) {
        let diff = self.store.apply(next_theme.clone());
        batch(|| {
            let mut mode_sig = self.mode;
            mode_sig.set_if_changed(next_mode);
            if !diff.is_empty() {
                let mut theme_sig = self.theme;
                theme_sig.set(next_theme);
            }
        });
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
        self.commit_theme(mode, next_theme);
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
        self.commit_theme(next_mode, theme);
    }

    /// Mutate the active root [`Theme`] incrementally via [`Theme::derive`], automatically
    /// cascading foundation-token edits into derived shadows and component themes.
    pub fn update(&self, mutate: impl FnOnce(&mut Theme)) {
        let next = self.store.with(|t| t.derive(mutate));
        self.set_theme(next);
    }

    /// Toggle between the built-in dark and light themes.
    pub fn toggle(&self) {
        let is_dark = self.store.with(|t| t.is_dark);
        self.set_mode(if is_dark {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        });
    }

    /// Synchronize an OS light/dark appearance notification when in [`ThemeMode::System`].
    pub fn apply_system_appearance(&self, dark: bool) {
        let mut flags = self.flags.get();
        flags.os_is_dark = dark;
        self.flags.set(flags);
        if !flags.custom && self.mode.get_untracked() == ThemeMode::System {
            let next_theme = Theme::for_dark(dark);
            let diff = self.store.apply(next_theme.clone());
            if !diff.is_empty() {
                let mut theme_sig = self.theme;
                theme_sig.set(next_theme);
            }
        }
    }
}

pub(crate) fn use_foreground() -> Option<ForegroundRole> {
    use_context::<ForegroundContext>().map(|ctx| ctx.0)
}

pub(crate) fn use_button_text_size() -> Option<ControlSize> {
    use_context::<ButtonTextContext>().map(|ctx| ctx.0)
}

fn provide_theme_store_on_scope(scope: ScopeId, store: ThemeStore) {
    scope.provide_context(ThemeStoreContext(store));
}

pub(crate) fn ensure_default_theme_on_scope(scope: ScopeId) {
    if scope.use_context::<ThemeStoreContext>().is_none() {
        let _ = ThemeController::new_on_scope(scope);
    }
}

pub(crate) fn use_theme_store() -> ThemeStore {
    if let Some(ctx) = use_context::<ThemeStoreContext>() {
        return ctx.0;
    }
    ThemeController::new_on_scope(current_scope()).store
}

/// Retrieve the nearest active reactive [`Theme`] from the current scope chain.
///
/// For most styling, prefer passing [`ColorToken`] or [`Elevation`] directly to
/// view modifiers instead of calling `use_theme()` closures. Use `use_theme()`
/// when reactive logic needs to inspect theme flags (such as `theme.with(|t| t.is_dark)`).
pub fn use_theme() -> ReadSignal<Theme> {
    use_theme_store().signal()
}

/// Retrieve the root [`ThemeController`] installed on the root scope (e.g. by `opale::App`
/// or [`mount_root_view`](crate::mount::mount_root_view)).
///
/// Use this to switch the global theme (`toggle`, `set_mode`, `set_theme`, `update`)
/// from any descendant callback without wrapping the root view in [`theme_provider`].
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
/// [`use_theme`] or using [`ColorToken`]s inside `child` immediately observes the
/// overridden theme. Static themes allocate zero reactive effects; reactive themes
/// register a single subtree-level invalidation effect driven by a glitch-free memo.
pub fn theme_provider<V: View>(
    theme: impl IntoProp<Theme>,
    child: impl FnOnce() -> V + 'static,
) -> impl View {
    ThemeProvider {
        theme: theme.into_prop(),
        child,
    }
}

/// Derive a scoped [`Theme`] override from the nearest enclosing theme by applying
/// `mutate` via [`Theme::derive`], without adding any wrapper node to
/// [`UiTree`](opale_core::UiTree).
///
/// Descendants automatically inherit parent dark/light hot-swapping while applying
/// the partial customization (and cascading foundation token edits into component
/// themes unless customized directly).
pub fn theme_override<V: View>(
    mutate: impl Fn(&mut Theme) + 'static,
    child: impl FnOnce() -> V + 'static,
) -> impl View {
    ThemeOverride { mutate, child }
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
        match self.theme {
            Prop::Static(theme) => {
                let signal = child_scope.create_signal(theme.clone()).read_only();
                let store = ThemeStore::new(theme, signal);
                provide_theme_store_on_scope(child_scope, store);
                let child_view = child_scope.run(self.child);
                cx.mount_in_scope(child_scope, child_view)
            }
            Prop::Reactive(getter) => {
                let memo = child_scope.create_memo(getter);
                let initial = memo.get_untracked();
                let store = ThemeStore::new(initial, memo.read_only());
                provide_theme_store_on_scope(child_scope, store.clone());

                // 零额外 UiTree 节点: 在注入主题后的子作用域内延迟构造并挂载 child.
                let child_view = child_scope.run(self.child);
                let child_node = cx.mount_in_scope(child_scope, child_view);

                // 整棵局部主题子树只注册 1 个单点失效 Effect, 取代每控件/每属性订阅.
                let patches = cx.patches();
                child_scope.create_effect(move || {
                    let next = memo.get();
                    let diff = store.apply(next);
                    if diff.is_empty() {
                        return;
                    }
                    let dirty = diff_to_dirty(diff);
                    patches.borrow_mut().invalidate_subtree(child_node, dirty);
                });

                child_node
            }
        }
    }
}

struct ThemeOverride<M, F> {
    mutate: M,
    child: F,
}

impl<V, M, F> View for ThemeOverride<M, F>
where
    V: View,
    M: Fn(&mut Theme) + 'static,
    F: FnOnce() -> V + 'static,
{
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let parent = use_theme();
        let mutate = self.mutate;
        ThemeProvider {
            theme: Prop::Reactive(Box::new(move || parent.with(|t| t.derive(&mutate)))),
            child: self.child,
        }
        .mount(cx)
    }
}

pub(crate) fn diff_to_dirty(diff: ThemeDiff) -> DirtyFlags {
    if diff.layout {
        DirtyFlags::LAYOUT | DirtyFlags::PAINT
    } else if diff.paint {
        DirtyFlags::PAINT
    } else {
        DirtyFlags::NONE
    }
}
