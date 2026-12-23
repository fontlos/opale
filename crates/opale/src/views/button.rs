//! Interactive declarative [`Button`] view built on [`container`](super::container).

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::layout::{Alignment, EdgeInsets};
use opale_platform::command::CursorIcon;
use opale_reactive::create_signal;
use opale_scene::{BoxShadow, Color};

use super::container;
use crate::mount::{AnyView, MountCx, View};

/// Interactive tactile button builder with reactive hover and press state transitions.
pub struct Button {
    child: AnyView,
    on_click: Option<Box<dyn FnMut()>>,
    base_color: Color,
    hover_color: Color,
    active_color: Color,
    border: Option<(f64, Color)>,
    shadow: Option<BoxShadow>,
    rounded: f64,
    padding: EdgeInsets,
    width: Option<f64>,
    height: Option<f64>,
    label: Option<String>,
}

/// Create an interactive [`Button`] wrapping `child` whose hover and press transitions update only `PAINT`.
pub fn button(child: impl View) -> Button {
    Button {
        child: child.into_any(),
        on_click: None,
        base_color: Color::from_rgb8(49, 50, 68),
        hover_color: Color::from_rgb8(69, 71, 90),
        active_color: Color::from_rgb8(88, 91, 112),
        border: None,
        shadow: None,
        rounded: 12.0,
        padding: EdgeInsets::symmetric(16.0, 10.0),
        width: None,
        height: None,
        label: None,
    }
}

impl Button {
    /// Register a primary-button click handler.
    pub fn on_click(mut self, cb: impl FnMut() + 'static) -> Self {
        self.on_click = Some(Box::new(cb));
        self
    }

    /// Set base, hovered, and pressed fill colors.
    pub const fn colors(mut self, base: Color, hover: Color, active: Color) -> Self {
        self.base_color = base;
        self.hover_color = hover;
        self.active_color = active;
        self
    }

    /// Set the button's corner radius in logical pixels.
    pub fn rounded(mut self, radius: f64) -> Self {
        self.rounded = sanitize_non_negative(radius);
        self
    }

    /// Set the button border width and color.
    pub fn border(mut self, width: f64, color: Color) -> Self {
        self.border = Some((sanitize_non_negative(width), color));
        self
    }

    /// Attach a [`BoxShadow`] to the button.
    pub const fn shadow(mut self, shadow: BoxShadow) -> Self {
        self.shadow = Some(shadow);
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
        let mut hovered = create_signal(false);
        let mut pressed = create_signal(false);
        let base = self.base_color;
        let hover = self.hover_color;
        let active = self.active_color;

        let mut semantics = Semantics::new(Role::Button).with_focusable(true);
        if let Some(label) = self.label {
            semantics = semantics.with_label(label);
        }

        let mut view = container()
            .rounded(self.rounded)
            .padding(self.padding)
            .align(Alignment::CENTER)
            .cursor(CursorIcon::Pointer)
            .focusable(true)
            .semantics(semantics)
            .background(move || {
                if pressed.get() {
                    active
                } else if hovered.get() {
                    hover
                } else {
                    base
                }
            })
            .on_hover(move |is_hovered| hovered.set(is_hovered))
            .on_press(move |is_pressed| pressed.set(is_pressed))
            .child(self.child);

        if let Some(on_click) = self.on_click {
            view = view.on_click(on_click);
        }
        if let Some((w, color)) = self.border {
            view = view.border(w, color);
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

fn sanitize_non_negative(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}
