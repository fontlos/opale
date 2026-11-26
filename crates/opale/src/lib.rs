//! Opale, a fine-grained reactive GUI framework.
//!
//! Applications typically import [`prelude`] (`use opale::prelude::*;`) for
//! declarative views, reactive state, and styling, while specialized types are
//! organized into layered modules ([`view`], [`reactive`], [`style`],
//! [`event`], [`window`], [`a11y`], and the low-level [`engine`] escape hatch).

// 门面是唯一知道具体后端并做 feature 组合的地方.

mod app;
mod mount;
mod prop;
mod views;

pub use app::App;
pub use mount::{AnyView, View, ViewSequence};
pub use views::ViewExt;

/// Fine-grained reactive primitives (`Signal`, `Memo`, `ScopeId`, `batch`, and implicit constructors).
pub use opale_reactive as reactive;

/// Declarative `View` protocol, unified reactive properties, and built-in views.
pub mod view {
    pub use crate::mount::{AnyView, EmptyView, View, ViewSequence};
    pub use crate::prop::{IntoProp, Prop};
    pub use crate::views::{
        Button, Container, FlexView, ForEach, MatchView, Show, StackView, ViewExt, button, column,
        container, for_each, match_view, rect, row, show, spacer, stack,
    };
}

/// Colors, shadows, layout insets, alignment, cursor icons, and 2D geometry types.
pub mod style {
    pub use opale_core::{AlignItems, Alignment, Axis, CursorIcon, EdgeInsets, Justify};
    pub use opale_core::{Point, Rect, Size};
    pub use opale_scene::{BoxShadow, Color, Vec2, hex, rgb, rgba};
}

/// Input events, pointer/keyboard descriptors, modifiers, and IME events.
pub mod event {
    pub use opale_core::{
        ElementState, EventPhase, ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey, PhysicalKey,
        PointerButton, PointerId, PointerType, ScrollDelta, UiEvent,
    };
}

/// Window descriptors, identifiers, and viewport/DPI geometry.
pub mod window {
    pub use opale_core::{PhysicalSize, Viewport, WindowDescriptor, WindowId};
}

/// Accessibility semantic roles and metadata.
pub mod a11y {
    pub use opale_core::{Role, Semantics};
}

/// Low-level retained engine, custom `Widget` authoring, and headless testing primitives.
pub mod engine {
    pub use crate::mount::{
        MountCx, SharedPatchQueue, drain_patches_until_quiescent, mount_root_view,
    };
    pub use opale_core::{
        Align, BoxConstraints, Clip, DirtyFlags, Engine, EventCx, Expanded, Flex, HostCommand,
        LayoutCx, NodeId, Padding, PaintCx, PatchQueue, PlatformEvent, Rectangle, Scene,
        SceneFragment, SizedBox, Stack, TreeMutator, TreePatch, UiTree, Widget, WidgetUpdater,
    };
}

/// Curated high-level imports for declarative Opale applications.
pub mod prelude {
    pub use crate::App;
    pub use crate::a11y::{Role, Semantics};
    pub use crate::reactive::{
        Memo, ReadSignal, ScopeId, Signal, batch, create_effect, create_memo, create_signal,
        current_scope, on_cleanup, untracked,
    };
    pub use crate::style::{
        AlignItems, Alignment, BoxShadow, Color, CursorIcon, EdgeInsets, Justify, hex, rgb, rgba,
    };
    pub use crate::view::{
        AnyView, IntoProp, Prop, View, ViewExt, ViewSequence, button, column, container, for_each,
        match_view, rect, row, show, spacer, stack,
    };
    pub use crate::window::WindowDescriptor;
}
