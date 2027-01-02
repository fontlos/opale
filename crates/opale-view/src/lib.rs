//! Headless declarative `View` layer, reactive property bindings, scoped theme
//! wiring, styling traits, and built-in UI controls for Opale.
//!
//! `opale-view` sits strictly below `opale` and has zero dependency on platform
//! hosts (`winit`), rendering backends (`vello_cpu`, `softbuffer`), text shaping
//! backends (`parley`), or `App`. Third-party component libraries can depend
//! directly on `opale-view` and `opale-theme` without compiling any windowing,
//! shaping, or rasterization stack.

pub mod mount;
pub mod prop;
pub mod theme;
pub mod views;

pub use mount::{
    AnyView, Empty, MountCx, SharedPatchQueue, SharedTextSystem, View,
    drain_patches_until_quiescent, mount_root_view, mount_root_view_with_text, shared_text_system,
};
pub use prop::{IntoColorProp, IntoProp, IntoShadowProp, Prop};
pub use theme::{
    ThemeController, theme_override, theme_provider, use_disabled, use_theme, use_theme_controller,
};
pub use views::{
    Button, ButtonVariant, Checkbox, Container, Flex, FlexLayout, ForEach, Interactive, Label,
    Match, ScrollAxis, ScrollView, Show, Slider, Stack, Styled, Switch, TextArea, TextInput,
    ViewExt, Wrap, button, checkbox, column, container, for_each, label, match_view, row,
    scroll_view, show, slider, spacer, stack, switch, text_area, text_input, wrap,
};
