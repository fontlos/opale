//! Opale, a fine-grained reactive GUI framework.
//!
//! `opale` is the thin composition root and user-facing facade wiring the
//! headless engine (`opale-core`), declarative view layer (`opale-view`),
//! layered theme data (`opale-theme`), reactive/async runtimes, text engine,
//! and pluggable host/renderer backends behind [`App`].
//!
//! Applications typically import [`prelude`] (`use opale::prelude::*;`) for
//! declarative views, reactive state, semantic tokens, and core color
//! constructors, while specialized types are organized into focused domain
//! modules ([`view`], [`reactive`], [`task`], [`color`], [`text`], [`layout`],
//! [`style`], [`geometry`], [`event`], [`window`], [`a11y`], [`host`],
//! [`render`], and the low-level [`engine`] escape hatch).

mod app;

pub use app::App;
pub use opale_view::{AnyView, FlexLayout, Interactive, Styled, View, ViewExt};

/// Fine-grained reactive primitives (`Signal`, `Memo`, `ScopeId`, `batch`, and implicit constructors).
pub use opale_reactive as reactive;

/// UI-thread async tasks, reactive resources/actions, host-backed timers, and cross-thread signal bridges.
pub mod task {
    pub use opale_async::{
        Action, Resource, SignalSender, Sleep, TaskHandle, create_action, create_resource,
        create_signal_sender, sleep, spawn_local,
    };
    #[cfg(not(target_arch = "wasm32"))]
    pub use opale_async::{BlockingTask, spawn_blocking};
}

/// Declarative `View` protocol, unified reactive properties, styling traits, and built-in views.
pub mod view {
    pub use opale_view::mount::{AnyView, Empty, View};
    pub use opale_view::prop::{IntoColorProp, IntoProp, IntoShadowProp, Prop};
    pub use opale_view::views::{
        Button, ButtonVariant, Checkbox, Container, Flex, FlexLayout, ForEach, Interactive, Label,
        Match, ScrollAxis, ScrollView, Show, Slider, Stack, Styled, Switch, TextArea, TextInput,
        ViewExt, Wrap, button, checkbox, column, container, for_each, label, match_view, row,
        scroll_view, show, slider, spacer, stack, switch, text_area, text_input, wrap,
    };
}

/// sRGB colors and CSS-style color constructors.
pub mod color {
    pub use opale_scene::color::{Color, hex, rgb, rgba};
}

/// Typography and font styling descriptors.
pub mod text {
    pub use opale_text::{FontFamily, FontStyle, FontWeight, LineHeight, TextAlign, TextStyle};
}

/// Alignment, axis direction, and box-model edge insets.
pub mod layout {
    pub use opale_core::layout::{AlignItems, Alignment, Axis, EdgeInsets, Justify};
}

/// Visual and interaction styling primitives (box shadows, cursors, interaction states, and layered themes).
pub mod style {
    pub use opale_platform::command::CursorIcon;
    pub use opale_scene::BoxShadow;
    pub use opale_theme::{
        ButtonSizeStyle, ButtonStateStyle, ButtonTheme, ButtonVariant, ButtonVariantPalette,
        CheckboxSizeStyle, CheckboxTheme, ColorSpec, ColorToken, ComponentThemes, ControlSize,
        ControlState, Elevation, LinearGradient, ScrollbarTheme, ShadowSpec, SliderSizeStyle,
        SliderTheme, SwitchSizeStyle, SwitchTheme, TextInputSizeStyle, TextInputTheme, TextRole,
        TextRoleStyle, Theme, ThemeColors, ThemeDiff, ThemeExtension, ThemeExtensions,
        ThemeMetrics, ThemeMode, ThemeRadii, ThemeShadows, ThemeSpacing, ThemeTypography,
    };
    pub use opale_view::theme::{
        ThemeController, theme_override, theme_provider, use_disabled, use_theme,
        use_theme_controller,
    };
}

/// 2D logical-pixel geometry primitives.
pub mod geometry {
    pub use opale_scene::{Point, Rect, RoundedRectRadii, Size, Vec2};
}

/// Input events, pointer/keyboard descriptors, modifiers, and IME events.
pub mod event {
    pub use opale_core::event::{EventPhase, UiEvent};
    pub use opale_platform::event::{
        ElementState, ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey, PhysicalKey,
        PointerButton, PointerId, PointerType, ScrollDelta,
    };
}

/// Window descriptors, identifiers, and viewport/DPI geometry.
pub mod window {
    pub use opale_platform::window::{PhysicalSize, Viewport, WindowDescriptor, WindowId};
}

/// Accessibility semantic roles and metadata.
pub mod a11y {
    pub use opale_core::a11y::{Role, Semantics};
}

/// Pluggable platform host contracts and optional built-in host backends.
pub mod host {
    pub use crate::app::DefaultHost;
    #[cfg(feature = "host-winit")]
    pub use opale_host_winit::WinitHost;
    pub use opale_platform::{HeadlessWindow, Host, HostHandler, INITIAL_WINDOW_ID, NoopHost};
}

/// Pluggable renderer contracts and optional built-in rendering backends.
pub mod render {
    pub use crate::app::DefaultRenderer;
    pub use opale_render::{
        Capabilities, Frame, NoopRenderer, OffscreenId, RenderError, RenderTarget, Renderer,
        RgbaImage, SurfaceId,
    };
    #[cfg(feature = "render-vello-cpu")]
    pub use opale_render_vello_cpu::CpuRenderer;
}

/// Low-level retained engine, custom `Widget` authoring, and headless testing primitives.
pub mod engine {
    pub use crate::app::{DefaultTextSystem, sync_all_fonts, sync_pending_fonts};
    pub use opale_async::AsyncRuntime;
    pub use opale_core::layout::BoxConstraints;
    pub use opale_core::{
        Engine, NodeId, PatchQueue, PreparedFrame, UiTree, Widget, patch, tree, widget,
    };
    pub use opale_platform::{HostCommand, PlatformEvent};
    pub use opale_scene::{Scene, SceneFragment};
    pub use opale_text::{
        Affinity, LineMetrics, NoopTextSystem, ShapedRun, TextHitTest, TextLayout, TextPosition,
        TextSystem,
    };
    #[cfg(feature = "text-parley")]
    pub use opale_text_parley::ParleyTextSystem;
    pub use opale_view::mount::{
        MountCx, SharedPatchQueue, SharedTextSystem, drain_patches_until_quiescent,
        mount_root_view, mount_root_view_with_text, shared_text_system,
    };
}

/// Curated high-level imports for declarative Opale applications.
pub mod prelude {
    pub use crate::App;
    pub use crate::color::{Color, rgb, rgba};
    pub use crate::reactive::{
        Memo, ReadSignal, Signal, batch, create_effect, create_memo, create_signal,
        provide_context, use_context,
    };
    pub use crate::style::{
        ColorSpec, ColorToken, ControlSize, Elevation, LinearGradient, TextRole,
    };
    pub use crate::view::{
        AnyView, FlexLayout, Interactive, IntoColorProp, IntoProp, IntoShadowProp, Prop,
        ScrollAxis, Styled, View, ViewExt, button, checkbox, column, container, for_each, label,
        match_view, row, scroll_view, show, slider, spacer, stack, switch, text_area, text_input,
        wrap,
    };
    pub use crate::window::WindowDescriptor;
}
