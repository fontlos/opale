//! Interactive declarative [`Button`] view with [`Theme`](crate::style::Theme) variants,
//! [`ControlState`] transitions, focus ring, and keyboard `Enter`/`Space` activation.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::layout::{Alignment, EdgeInsets};
use opale_platform::command::CursorIcon;
use opale_platform::event::{ElementState, LogicalKey, NamedKey};
use opale_reactive::create_signal;
use opale_scene::{BoxShadow, Color};

use super::container;
use super::styled::{Interactive, Styled, sanitize_non_negative};
use crate::mount::{AnyView, MountCx, View};
use crate::prop::{IntoProp, Prop};
use crate::theme::{ControlState, ForegroundContext, Theme, use_disabled, use_theme};

/// Visual style variant for [`Button`] resolved from the active [`Theme`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonVariant {
    /// Standard secondary surface button (`surface_elevated` + subtle border).
    #[default]
    Secondary,
    /// High-emphasis primary action button (`primary` fill + `on_primary` foreground).
    Primary,
    /// Destructive action button (`danger` fill + `on_primary` foreground).
    Danger,
    /// Transparent button revealing surface tint on hover and press.
    Ghost,
}

/// Interactive tactile button builder driven by [`Theme`] and [`ControlState`].
///
/// Supports pointer click, keyboard focus ring, `Enter`/`Space` activation, and
/// inherited `.disabled(...)` styling with `PAINT`-only reactive updates.
pub struct Button {
    child: AnyView,
    on_click: Option<Box<dyn FnMut()>>,
    variant: ButtonVariant,
    custom_colors: Option<(Color, Color, Color)>,
    border: Option<(f64, Color)>,
    shadow: Option<Prop<BoxShadow>>,
    rounded: Option<f64>,
    padding: EdgeInsets,
    width: Option<f64>,
    height: Option<f64>,
    label: Option<String>,
}

/// Create an interactive [`Button`] wrapping `child` whose state transitions update only `PAINT`.
pub fn button(child: impl View) -> Button {
    Button {
        child: child.into_any(),
        on_click: None,
        variant: ButtonVariant::Secondary,
        custom_colors: None,
        border: None,
        shadow: None,
        rounded: None,
        padding: EdgeInsets::symmetric(16.0, 10.0),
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

    /// Override base, hovered, and pressed fill colors explicitly.
    pub const fn colors(mut self, base: Color, hover: Color, active: Color) -> Self {
        self.custom_colors = Some((base, hover, active));
        self
    }

    /// Set the button's corner radius in logical pixels (defaults to `theme.radii.lg`).
    pub fn rounded(mut self, radius: f64) -> Self {
        self.rounded = Some(sanitize_non_negative(radius));
        self
    }

    /// Set an explicit unfocused border width and color.
    pub fn border(mut self, width: f64, color: Color) -> Self {
        self.border = Some((sanitize_non_negative(width), color));
        self
    }

    /// Attach a static or reactive [`BoxShadow`] to the button.
    pub fn shadow(mut self, shadow: impl IntoProp<BoxShadow>) -> Self {
        self.shadow = Some(shadow.into_prop());
        self
    }

    /// Set inner padding around the button content (`f64`, `(h, v)`, or [`EdgeInsets`]).
    pub fn padding(mut self, insets: impl Into<EdgeInsets>) -> Self {
        self.padding = insets.into();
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
        let theme = use_theme();
        let disabled = use_disabled();
        let mut hovered = create_signal(false);
        let mut pressed = create_signal(false);
        let mut focused = create_signal(false);

        let variant = self.variant;
        let custom_colors = self.custom_colors;
        let custom_border = self.border;

        let mut semantics = Semantics::new(Role::Button).with_focusable(true);
        if let Some(label) = self.label {
            semantics = semantics.with_label(label);
        }

        // Primary / Danger 变体自动向子 Label 提供高对比度前景色 (on_primary), 显式 .color() 仍可覆盖.
        let child_view: AnyView = if custom_colors.is_none()
            && matches!(variant, ButtonVariant::Primary | ButtonVariant::Danger)
        {
            let on_primary = cx
                .scope()
                .create_memo(move || theme.with(|t| t.colors.on_primary))
                .read_only();
            ForegroundScopeView {
                color: on_primary,
                child: self.child,
            }
            .into_any()
        } else {
            self.child
        };

        let on_click = self.on_click.map(|cb| Rc::new(RefCell::new(cb)));
        let on_click_for_key = on_click.clone();
        let space_pressed = Rc::new(Cell::new(false));
        let space_pressed_for_focus = Rc::clone(&space_pressed);

        let mut view = container()
            .padding(self.padding)
            .align(Alignment::CENTER)
            .cursor(CursorIcon::Pointer)
            .focusable(true)
            .semantics(semantics)
            .background(move || {
                let is_disabled = disabled.is_some_and(|d| d.get());
                let state =
                    ControlState::resolve(is_disabled, pressed.get(), hovered.get(), focused.get());
                theme.with(|t| resolve_fill(t, variant, custom_colors, state))
            })
            .dynamic_border(move || {
                let is_disabled = disabled.is_some_and(|d| d.get());
                let is_focused = focused.get() && !is_disabled;
                theme.with(|t| {
                    if is_focused {
                        // Primary/Danger 实色填充与 focus_ring 同色系, 改用高对比度 on_primary 内焦点环.
                        let ring_color = if custom_colors.is_none()
                            && matches!(variant, ButtonVariant::Primary | ButtonVariant::Danger)
                        {
                            t.colors.on_primary.with_alpha(0.85)
                        } else {
                            t.colors.focus_ring
                        };
                        Some((2.0, ring_color))
                    } else if let Some(b) = custom_border {
                        Some(b)
                    } else if custom_colors.is_none()
                        && (variant == ButtonVariant::Secondary
                            || (is_disabled
                                && matches!(
                                    variant,
                                    ButtonVariant::Primary | ButtonVariant::Danger
                                )))
                    {
                        let color = if is_disabled {
                            t.colors.border
                        } else {
                            t.colors.border_strong
                        };
                        Some((1.0, color))
                    } else {
                        None
                    }
                })
            })
            .on_hover(move |is_hovered| hovered.set(is_hovered))
            .on_press(move |is_pressed| pressed.set(is_pressed))
            .on_focus(move |is_focused| {
                if !is_focused && space_pressed_for_focus.replace(false) {
                    pressed.set(false);
                }
                focused.set(is_focused);
            })
            .on_key(move |event_cx, key| {
                // Button 自身的 Enter (按下) / Space (松开) 键盘激活逻辑, 不污染通用 BoxWidget.
                if key.modifiers.control || key.modifiers.alt || key.modifiers.meta {
                    return;
                }
                match (&key.logical_key, key.state) {
                    (LogicalKey::Named(NamedKey::Enter), ElementState::Pressed) if !key.repeat => {
                        if let Some(cb) = &on_click_for_key {
                            (cb.borrow_mut())();
                        }
                        event_cx.stop_propagation();
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Pressed) if !key.repeat => {
                        space_pressed.set(true);
                        pressed.set(true);
                        event_cx.stop_propagation();
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Released)
                        if space_pressed.replace(false) =>
                    {
                        pressed.set(false);
                        if let Some(cb) = &on_click_for_key {
                            (cb.borrow_mut())();
                        }
                        event_cx.stop_propagation();
                    }
                    _ => {}
                }
            })
            .child(child_view);

        if let Some(radius) = self.rounded {
            view = view.rounded(radius);
        } else {
            view = view.rounded(move || theme.with(|t| t.radii.lg));
        }

        if let Some(cb) = on_click {
            view = view.on_click(move || {
                (cb.borrow_mut())();
            });
        }
        if let Some(shadow) = self.shadow {
            view = view.shadow(shadow);
        }
        if let Some(w) = self.width {
            view = view.width(w);
        }
        if let Some(h) = self.height {
            view = view.height(h);
        }

        view.mount(cx)
    }
}

struct ForegroundScopeView {
    color: opale_reactive::ReadSignal<Color>,
    child: AnyView,
}

impl View for ForegroundScopeView {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let child_scope = cx.scope().child();
        child_scope.provide_context(ForegroundContext(self.color));
        cx.mount_in_scope(child_scope, self.child)
    }
}

fn resolve_fill(
    theme: &Theme,
    variant: ButtonVariant,
    custom_colors: Option<(Color, Color, Color)>,
    state: ControlState,
) -> Color {
    if let Some((base, hover, active)) = custom_colors {
        return match state {
            ControlState::Disabled => base.with_alpha(0.42),
            ControlState::Active => active,
            ControlState::Hover => hover,
            ControlState::Focus | ControlState::Normal => base,
        };
    }

    let c = &theme.colors;
    match variant {
        ButtonVariant::Secondary => match state {
            ControlState::Disabled => c.surface_elevated.with_alpha(0.5),
            ControlState::Active => c.surface_active,
            ControlState::Hover => c.surface_hover,
            ControlState::Focus | ControlState::Normal => c.surface_elevated,
        },
        ButtonVariant::Primary => match state {
            // 禁用态回落中性弱化表面, 保证子 Label 的 text_disabled 在深浅主题下均保持清晰对比度.
            ControlState::Disabled => c.surface_elevated.with_alpha(0.55),
            ControlState::Active => c.primary_active,
            ControlState::Hover => c.primary_hover,
            ControlState::Focus | ControlState::Normal => c.primary,
        },
        ButtonVariant::Danger => match state {
            ControlState::Disabled => c.surface_elevated.with_alpha(0.55),
            ControlState::Active => c.danger_active,
            ControlState::Hover => c.danger_hover,
            ControlState::Focus | ControlState::Normal => c.danger,
        },
        ButtonVariant::Ghost => match state {
            ControlState::Disabled => Color::TRANSPARENT,
            ControlState::Active => c.surface_active,
            ControlState::Hover => c.surface_hover,
            ControlState::Focus | ControlState::Normal => Color::TRANSPARENT,
        },
    }
}
