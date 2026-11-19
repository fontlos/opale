//! Interactive declarative [`Button`] view built on [`container`](super::container).

use opale_core::{Alignment, CursorIcon, EdgeInsets, NodeId, Role, Semantics};
use opale_scene::{BoxShadow, Color};

use super::container;
use crate::view::{MountCx, View};

/// Interactive tactile button builder with reactive hover and press state transitions.
pub struct Button<V> {
    child: V,
    on_click: Box<dyn FnMut()>,
    base_color: Color,
    hover_color: Color,
    active_color: Color,
    border: Option<(f64, Color)>,
    shadow: Option<BoxShadow>,
    corner_radius: f64,
    padding: EdgeInsets,
    width: Option<f64>,
    height: Option<f64>,
    label: Option<String>,
}

/// Create an interactive [`Button`] whose hover and press transitions update only `PAINT`.
pub fn button<V: View>(child: V, on_click: impl FnMut() + 'static) -> Button<V> {
    Button {
        child,
        on_click: Box::new(on_click),
        base_color: Color::from_rgb8(49, 50, 68),
        hover_color: Color::from_rgb8(69, 71, 90),
        active_color: Color::from_rgb8(88, 91, 112),
        border: None,
        shadow: None,
        corner_radius: 12.0,
        padding: EdgeInsets::symmetric(16.0, 10.0),
        width: None,
        height: None,
        label: None,
    }
}

impl<V: View> Button<V> {
    /// Set base, hovered, and pressed fill colors.
    pub const fn colors(mut self, base: Color, hover: Color, active: Color) -> Self {
        self.base_color = base;
        self.hover_color = hover;
        self.active_color = active;
        self
    }

    /// Set the button's corner radius in logical pixels.
    pub fn corner_radius(mut self, radius: f64) -> Self {
        self.corner_radius = radius.max(0.0);
        self
    }

    /// Set the button border width and color.
    pub fn border(mut self, width: f64, color: Color) -> Self {
        self.border = Some((width.max(0.0), color));
        self
    }

    /// Attach a [`BoxShadow`] to the button.
    pub const fn shadow(mut self, shadow: BoxShadow) -> Self {
        self.shadow = Some(shadow);
        self
    }

    /// Set inner padding around the button content.
    pub const fn padding(mut self, insets: EdgeInsets) -> Self {
        self.padding = insets;
        self
    }

    /// Set fixed width and height in logical pixels.
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.width = Some(width.max(0.0));
        self.height = Some(height.max(0.0));
        self
    }

    /// Attach an accessible label exposed via [`Semantics`].
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl<V: View> View for Button<V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let scope = cx.scope();
        let hovered = scope.signal(false);
        let pressed = scope.signal(false);
        let base = self.base_color;
        let hover = self.hover_color;
        let active = self.active_color;

        let mut semantics = Semantics::new(Role::Button).with_focusable(true);
        if let Some(label) = self.label {
            semantics = semantics.with_label(label);
        }

        let mut view = container(self.child)
            .corner_radius(self.corner_radius)
            .padding_insets(self.padding)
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
            .on_click(self.on_click);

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
