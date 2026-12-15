//! Opale, a fine-grained reactive GUI framework.
//!
//! Applications typically import [`prelude`] (`use opale::prelude::*;`) for
//! declarative views, reactive state, and styling, while specialized types are
//! organized into layered modules ([`view`], [`reactive`], [`style`],
//! [`event`], [`window`], [`a11y`], and the low-level [`engine`] escape hatch).

// 组合后端与 feature

mod app;
mod mount;
mod prop;
mod views;

pub use app::App;
pub use mount::{AnyView, View};
pub use views::ViewExt;

/// Fine-grained reactive primitives (`Signal`, `Memo`, `ScopeId`, `batch`, and implicit constructors).
pub use opale_reactive as reactive;

/// UI-thread async tasks, host-backed timers, and cross-thread signal bridges.
pub mod task {
    #[cfg(not(target_arch = "wasm32"))]
    pub use opale_async::{BlockingTask, spawn_blocking};
    pub use opale_async::{
        SignalSender, Sleep, TaskHandle, create_signal_sender, sleep, spawn_local,
    };
}

/// Declarative `View` protocol, unified reactive properties, and built-in views.
pub mod view {
    pub use crate::mount::{AnyView, Empty, View};
    pub use crate::prop::{IntoProp, Prop};
    pub use crate::views::{
        Button, Container, Flex, ForEach, Label, Match, Show, Stack, TextInput, ViewExt, button,
        column, container, for_each, label, match_view, rect, row, show, spacer, stack, text_input,
    };
}

/// Colors, shadows, typography, layout insets, alignment, cursor icons, and 2D geometry types.
pub mod style {
    pub use opale_core::layout::{AlignItems, Alignment, Axis, EdgeInsets, Justify};
    pub use opale_platform::command::CursorIcon;
    pub use opale_scene::color::{Color, hex, rgb, rgba};
    pub use opale_scene::{BoxShadow, Point, Rect, Size, Vec2};
    pub use opale_text::{FontFamily, FontStyle, FontWeight, LineHeight, TextAlign, TextStyle};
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

/// Low-level retained engine, custom `Widget` authoring, and headless testing primitives.
pub mod engine {
    #[cfg(feature = "render-vello-cpu")]
    pub use crate::app::sync_pending_fonts;
    pub use crate::mount::{
        MountCx, SharedPatchQueue, SharedTextSystem, drain_patches_until_quiescent,
        mount_root_view, mount_root_view_with_text,
    };
    pub use opale_async::AsyncRuntime;
    pub use opale_core::Engine;
    pub use opale_core::layout::BoxConstraints;
    pub use opale_core::patch::{PatchQueue, TreeMutator, TreePatch, WidgetUpdater};
    pub use opale_core::tree::{DirtyFlags, NodeId, UiTree};
    pub use opale_core::widget::{
        Align, Clip, EventCx, Expanded, Flex, LayoutCx, Opacity, Padding, PaintCx, Rectangle,
        SizedBox, Stack, Visibility, Widget,
    };
    pub use opale_platform::{HostCommand, PlatformEvent};
    pub use opale_scene::{Scene, SceneFragment};
    pub use opale_text::{LineMetrics, ShapedRun, TextLayout, TextSystem};
}

/// Curated high-level imports for declarative Opale applications.
pub mod prelude {
    pub use crate::App;
    pub use crate::reactive::{
        Memo, ReadSignal, Signal, batch, create_effect, create_memo, create_signal,
        provide_context, use_context,
    };
    pub use crate::style::{Color, rgb, rgba};
    pub use crate::view::{
        AnyView, IntoProp, Prop, View, ViewExt, button, column, container, for_each, label,
        match_view, rect, row, show, spacer, stack, text_input,
    };
    pub use crate::window::WindowDescriptor;
}
