//! Opale, a reactive GUI framework.

// 门面是唯一知道具体后端并做 feature 组合的地方.

mod app;
mod prop;
mod view;
mod views;

pub use app::App;
pub use opale_core::{
    Align, Alignment, Axis, BoxConstraints, Clip, Color, CrossAxisAlignment, CursorIcon,
    DirtyFlags, EdgeInsets, ElementState, Engine, EventPhase, Expanded, Flex, HostCommand,
    ImeEvent, KeyEvent, LogicalKey, MainAxisAlignment, Modifiers, NamedKey, NodeId, Padding,
    PatchQueue, PhysicalKey, PhysicalSize, PlatformEvent, Point, PointerButton, PointerId,
    PointerType, Rect, Rectangle, Role, Scene, SceneFragment, ScrollDelta, Semantics, Size,
    SizedBox, Stack, TreePatch, UiEvent, UiTree, Viewport, Widget, WindowDescriptor, WindowId,
};
pub use opale_reactive::{EffectId, Memo, ReactiveRuntime, ScopeId, Signal, batch, untracked};
pub use opale_scene::{BoxShadow, Vec2};
pub use prop::{IntoProp, Prop};
pub use view::{
    AnyView, EmptyView, MountCx, SharedPatchQueue, View, ViewSequence,
    drain_patches_until_quiescent, mount_root_view,
};
pub use views::{
    Button, Container, FlexView, ForEach, Show, StackView, align, button, clip, column, container,
    expanded, for_each, padding, rect, row, show, sized_box, spacer, stack,
};

/// Common imports for applications.
pub mod prelude {
    pub use crate::{
        Align, Alignment, AnyView, App, Axis, BoxConstraints, BoxShadow, Button, Clip, Color,
        Container, CrossAxisAlignment, CursorIcon, EdgeInsets, EffectId, Engine, EventPhase,
        Expanded, Flex, IntoProp, MainAxisAlignment, Memo, NodeId, Padding, Prop, ReactiveRuntime,
        Rectangle, Role, ScopeId, Semantics, Signal, Size, SizedBox, Stack, UiEvent, UiTree, Vec2,
        View, ViewSequence, Viewport, Widget, WindowDescriptor, align, batch, button, clip, column,
        container, expanded, for_each, padding, rect, row, show, sized_box, spacer, stack,
        untracked,
    };
}
