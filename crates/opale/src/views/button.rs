//! Interactive declarative [`Button`] view backed by a dedicated zero-effect
//! `ButtonWidget` driven by [`ButtonTheme`](crate::style::ButtonTheme),
//! [`ControlSize`], [`ControlState`], and keyboard `Enter`/`Space` activation.

use std::any::Any;

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::event::{EventPhase, UiEvent};
use opale_core::layout::{Alignment, BoxConstraints, EdgeInsets};
use opale_core::tree::DirtyFlags;
use opale_core::widget::{EventCx, LayoutCx, PaintCx, Widget};
use opale_platform::command::CursorIcon;
use opale_platform::event::{ElementState, LogicalKey, NamedKey, PointerButton};
use opale_reactive::untracked;
use opale_scene::{Color, Point, Rect, Size};
pub use opale_theme::ButtonVariant;
use opale_theme::{ColorSpec, ControlSize, ControlState, ShadowSpec};

use super::styled::{paint_rounded_box, resolve_axis, sanitize_non_negative};
use crate::mount::{AnyView, MountCx, View};
use crate::prop::{IntoShadowProp, Prop};
use crate::theme::{
    ButtonTextContext, ForegroundContext, ForegroundRole, ThemeStore, use_theme_store,
};

struct ButtonWidget {
    theme: ThemeStore,
    variant: ButtonVariant,
    control_size: ControlSize,
    custom_colors: Option<(Color, Color, Color)>,
    border: Option<(f64, ColorSpec)>,
    shadow: Option<ShadowSpec>,
    rounded: Option<f64>,
    padding: Option<EdgeInsets>,
    width: Option<f64>,
    height: Option<f64>,
    on_click: Option<Box<dyn FnMut()>>,
    hovered: bool,
    pressed: bool,
    focused: bool,
    space_pressed: bool,
}

impl ButtonWidget {
    fn trigger_click(&mut self) {
        if let Some(cb) = self.on_click.as_mut() {
            cb();
        }
    }
}

impl Widget for ButtonWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let size_style = self
            .theme
            .with(|t| t.components.button.size_style(self.control_size));
        let padding = self.padding.unwrap_or(size_style.padding);
        let min_height = if self.height.is_some() {
            None
        } else {
            Some(size_style.min_height)
        };

        let (min_w, max_w) = resolve_axis(bc.min().width, bc.max().width, self.width, None, None);
        let (min_h, max_h) = resolve_axis(
            bc.min().height,
            bc.max().height,
            self.height,
            min_height,
            None,
        );

        let own_bc = BoxConstraints::new(Size::new(min_w, min_h), Size::new(max_w, max_h));
        let inner_bc = own_bc.deflate(padding).loosen();

        let child_count = cx.child_count();
        let mut content = Size::ZERO;
        for idx in 0..child_count {
            if let Some(child) = cx.child_at(idx) {
                let sz = cx.layout_child(child, inner_bc);
                content.width = content.width.max(sz.width);
                content.height = content.height.max(sz.height);
            }
        }

        let natural = own_bc.constrain(Size::new(
            content.width + padding.horizontal(),
            content.height + padding.vertical(),
        ));
        let inner_area = Size::new(
            (natural.width - padding.horizontal()).max(0.0),
            (natural.height - padding.vertical()).max(0.0),
        );

        for idx in 0..child_count {
            if let Some(child) = cx.child_at(idx) {
                let child_size = cx.child_size(child);
                let offset = Alignment::CENTER.position(inner_area, child_size);
                cx.place_child(
                    child,
                    Point::new(padding.left + offset.x, padding.top + offset.y),
                );
            }
        }

        natural
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let is_disabled = cx.is_disabled();
        let is_focused = self.focused && !is_disabled;
        let state = ControlState::resolve(is_disabled, self.pressed, self.hovered, self.focused);

        let (rounded, shadow, background, border) = self.theme.with(|t| {
            let btn = &t.components.button;
            let size_style = btn.size_style(self.control_size);
            let palette = btn.palette(self.variant);
            let state_style = palette.for_state(state);

            let rounded = self.rounded.unwrap_or(size_style.radius);
            let shadow = self.shadow.and_then(|s| s.resolve(&t.shadows));
            let background = if let Some((base, hover, active)) = self.custom_colors {
                match state {
                    ControlState::Disabled => base.with_alpha(t.metrics.disabled_opacity),
                    ControlState::Active => active,
                    ControlState::Hover => hover,
                    ControlState::Focus | ControlState::Normal => base,
                }
            } else {
                state_style.background
            };

            let border = if is_focused {
                if self.custom_colors.is_some() {
                    Some((t.metrics.focus_ring_width, t.colors.focus_ring))
                } else {
                    Some(palette.focus_ring)
                }
            } else if let Some((w, spec)) = self.border {
                Some((w, spec.resolve(&t.colors)))
            } else if self.custom_colors.is_none() {
                state_style.border
            } else {
                None
            };

            (rounded, shadow, background, border)
        });

        let bounds = cx.bounds();
        paint_rounded_box(
            cx.scene(),
            bounds,
            rounded,
            shadow,
            Some(background),
            border,
        );
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        bounds.contains(point)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<CursorIcon> {
        Some(CursorIcon::Pointer)
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        if cx.phase() != EventPhase::Target {
            return;
        }
        match event {
            UiEvent::PointerEnter { .. } => {
                if !self.hovered {
                    self.hovered = true;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::PointerLeave { .. } => {
                if self.hovered {
                    self.hovered = false;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::PointerDown {
                pointer,
                button: PointerButton::Left,
                ..
            } => {
                self.pressed = true;
                cx.capture_pointer(*pointer);
                cx.request_focus();
                cx.mark_dirty(DirtyFlags::PAINT);
                cx.stop_propagation();
            }
            UiEvent::PointerUp {
                button: PointerButton::Left,
                position,
                ..
            } if self.pressed => {
                self.pressed = false;
                cx.mark_dirty(DirtyFlags::PAINT);
                if cx.bounds().contains(*position) {
                    self.trigger_click();
                }
                cx.stop_propagation();
            }
            UiEvent::WindowFocused(false) if self.pressed || self.space_pressed => {
                self.pressed = false;
                self.space_pressed = false;
                cx.mark_dirty(DirtyFlags::PAINT);
            }
            UiEvent::FocusIn => {
                if !self.focused {
                    self.focused = true;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::FocusOut => {
                let changed = self.focused || self.pressed || self.space_pressed;
                self.focused = false;
                self.pressed = false;
                self.space_pressed = false;
                if changed {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::KeyInput(key) => {
                if key.modifiers.control || key.modifiers.alt || key.modifiers.meta {
                    return;
                }
                match (&key.logical_key, key.state) {
                    (LogicalKey::Named(NamedKey::Enter), ElementState::Pressed) if !key.repeat => {
                        self.trigger_click();
                        cx.stop_propagation();
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Pressed) if !key.repeat => {
                        self.space_pressed = true;
                        self.pressed = true;
                        cx.mark_dirty(DirtyFlags::PAINT);
                        cx.stop_propagation();
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Released)
                        if self.space_pressed =>
                    {
                        self.space_pressed = false;
                        self.pressed = false;
                        cx.mark_dirty(DirtyFlags::PAINT);
                        self.trigger_click();
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Interactive tactile button builder driven by [`ButtonTheme`](crate::style::ButtonTheme),
/// [`ControlSize`], and [`ControlState`].
///
/// Uses a dedicated retained `ButtonWidget` with zero per-button reactive signals or
/// theme effects: pointer hover, press, keyboard focus ring, `Enter`/`Space` activation,
/// and `.disabled(...)` styling all resolve directly during `layout`/`paint`.
pub struct Button {
    child: AnyView,
    on_click: Option<Box<dyn FnMut()>>,
    variant: ButtonVariant,
    control_size: ControlSize,
    custom_colors: Option<(Color, Color, Color)>,
    border: Option<(f64, ColorSpec)>,
    shadow: Option<Prop<ShadowSpec>>,
    rounded: Option<f64>,
    padding: Option<EdgeInsets>,
    width: Option<f64>,
    height: Option<f64>,
    label: Option<String>,
}

/// Create an interactive [`Button`] wrapping `child` with defaults from [`ButtonTheme`](crate::style::ButtonTheme).
pub fn button(child: impl View) -> Button {
    Button {
        child: child.into_any(),
        on_click: None,
        variant: ButtonVariant::Secondary,
        control_size: ControlSize::Md,
        custom_colors: None,
        border: None,
        shadow: None,
        rounded: None,
        padding: None,
        width: None,
        height: None,
        label: None,
    }
}

impl Button {
    /// Register a primary-button click or keyboard activation handler.
    pub fn on_click(mut self, cb: impl FnMut() + 'static) -> Self {
        self.on_click = Some(Box::new(cb));
        self
    }

    /// Select a themed [`ButtonVariant`].
    pub const fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Convenience shortcut for [`ButtonVariant::Primary`].
    pub const fn primary(self) -> Self {
        self.variant(ButtonVariant::Primary)
    }

    /// Convenience shortcut for [`ButtonVariant::Danger`].
    pub const fn danger(self) -> Self {
        self.variant(ButtonVariant::Danger)
    }

    /// Convenience shortcut for [`ButtonVariant::Ghost`].
    pub const fn ghost(self) -> Self {
        self.variant(ButtonVariant::Ghost)
    }

    /// Select a semantic [`ControlSize`] resolved from `theme.components.button`.
    pub const fn control_size(mut self, size: ControlSize) -> Self {
        self.control_size = size;
        self
    }

    /// Convenience shortcut for [`ControlSize::Sm`] (compact button).
    pub const fn sm(self) -> Self {
        self.control_size(ControlSize::Sm)
    }

    /// Convenience shortcut for [`ControlSize::Md`] (standard button).
    pub const fn md(self) -> Self {
        self.control_size(ControlSize::Md)
    }

    /// Convenience shortcut for [`ControlSize::Lg`] (prominent button).
    pub const fn lg(self) -> Self {
        self.control_size(ControlSize::Lg)
    }

    /// Override base, hovered, and pressed fill colors explicitly.
    pub const fn colors(mut self, base: Color, hover: Color, active: Color) -> Self {
        self.custom_colors = Some((base, hover, active));
        self
    }

    /// Override the button's corner radius in logical pixels.
    pub fn rounded(mut self, radius: f64) -> Self {
        self.rounded = Some(sanitize_non_negative(radius));
        self
    }

    /// Set an explicit unfocused border width and color (`Color` or [`ColorToken`](crate::style::ColorToken)).
    pub fn border(mut self, width: f64, color: impl Into<ColorSpec>) -> Self {
        self.border = Some((sanitize_non_negative(width), color.into()));
        self
    }

    /// Attach a static ([`BoxShadow`](opale_scene::BoxShadow) / [`Elevation`](crate::style::Elevation))
    /// or reactive shadow to the button.
    pub fn shadow(mut self, shadow: impl IntoShadowProp) -> Self {
        self.shadow = Some(shadow.into_shadow_prop());
        self
    }

    /// Override inner padding around the button content (`f64`, `(h, v)`, or [`EdgeInsets`]).
    pub fn padding(mut self, insets: impl Into<EdgeInsets>) -> Self {
        self.padding = Some(insets.into());
        self
    }

    /// Set a fixed logical width.
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(sanitize_non_negative(width));
        self
    }

    /// Set a fixed logical height.
    pub fn height(mut self, height: f64) -> Self {
        self.height = Some(sanitize_non_negative(height));
        self
    }

    /// Set fixed width and height in logical pixels.
    pub fn size(self, width: f64, height: f64) -> Self {
        self.width(width).height(height)
    }

    /// Attach an accessible name exposed to assistive technologies via [`Semantics`].
    pub fn aria_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl View for Button {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let theme = use_theme_store();
        let initial_shadow = match &self.shadow {
            Some(Prop::Static(spec)) => Some(*spec),
            Some(Prop::Reactive(getter)) => Some(untracked(getter)),
            None => None,
        };

        let mut semantics = Semantics::new(Role::Button).with_focusable(true);
        if let Some(label) = self.label {
            semantics = semantics.with_label(label);
        }

        let widget = ButtonWidget {
            theme,
            variant: self.variant,
            control_size: self.control_size,
            custom_colors: self.custom_colors,
            border: self.border,
            shadow: initial_shadow,
            rounded: self.rounded,
            padding: self.padding,
            width: self.width,
            height: self.height,
            on_click: self.on_click,
            hovered: false,
            pressed: false,
            focused: false,
            space_pressed: false,
        };

        let node = cx.create_node(widget);
        cx.tree_mut().set_semantics(node, semantics);

        // 向子节点注入纯 Copy 的按钮文本尺寸与前景色上下文 (零 Memo, 零 Effect, 零额外节点).
        let child_scope = cx.scope().child();
        child_scope.provide_context(ButtonTextContext(self.control_size));
        if self.custom_colors.is_none() {
            child_scope.provide_context(ForegroundContext(ForegroundRole::Button(self.variant)));
        }
        let child_id = cx.mount_in_scope(child_scope, self.child);
        cx.tree_mut().set_children(node, vec![child_id]);

        if let Some(Prop::Reactive(getter)) = self.shadow
            && let Some(initial) = initial_shadow
        {
            cx.bind_paint_with_initial(node, initial, getter, |w: &mut ButtonWidget, next| {
                w.shadow = Some(next);
            });
        }

        node
    }
}
