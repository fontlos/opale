//! Shared box-model builder ([`BoxStyle`]) and [`Styled`] / [`Interactive`] traits.
//!
//! Built-in containers ([`Container`](super::Container), [`Flex`](super::Flex),
//! [`Stack`](super::Stack), [`Wrap`](super::Wrap), [`ForEach`](super::ForEach),
//! [`ScrollView`](super::ScrollView)) embed [`BoxStyle`] and implement
//! [`Styled`] / [`Interactive`], gaining full box styling and interaction methods
//! without macro forwarding or extra `UiTree` nodes when unstyled.

use opale_core::NodeId;
use opale_core::a11y::Semantics;
use opale_core::layout::{Alignment, EdgeInsets};
use opale_platform::command::CursorIcon;
use opale_reactive::untracked;
use opale_scene::RoundedRectRadii;
use opale_theme::{ColorSpec, LinearGradient, ShadowSpec};

use super::box_widget::{BoxDimensions, BoxInteraction, BoxVisual, BoxWidget};
use super::common::{is_sharp_radii, sanitize_dim, sanitize_non_negative, sanitize_radii};
use crate::mount::{AnyView, MountCx, View};
use crate::prop::{IntoColorProp, IntoProp, IntoShadowProp, Prop};
use crate::theme::use_theme_store;

type PropBinder = Box<dyn FnOnce(NodeId, &MountCx<'_>)>;

/// Opaque box-model builder state backing [`Styled`] and [`Interactive`] containers.
///
/// External crates cannot construct or inspect this type directly; built-in
/// containers expose its capabilities through [`Styled`] and [`Interactive`].
#[doc(hidden)]
#[derive(Default)]
pub struct BoxStyle {
    visual: BoxVisual,
    dims: BoxDimensions,
    interaction: Option<Box<BoxInteraction>>,
    styled: bool,
    needs_theme: bool,
    semantics: Option<Semantics>,
    binders: Vec<PropBinder>,
}

impl BoxStyle {
    fn interaction_mut(&mut self) -> &mut BoxInteraction {
        self.interaction
            .get_or_insert_with(|| Box::new(BoxInteraction::default()))
    }

    pub(crate) fn set_background(&mut self, color: impl IntoColorProp) {
        self.styled = true;
        match color.into_color_prop() {
            Prop::Static(spec) => {
                self.needs_theme |= spec.is_themed();
                self.visual.background = Some(spec);
            }
            Prop::Reactive(getter) => {
                // 响应式颜色闭包可能在运行期切换到 Token, 挂载时直接借用轻量 ThemeStore.
                self.needs_theme = true;
                let initial = untracked(&getter);
                self.visual.background = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, ColorSpec>(
                        node,
                        initial,
                        getter,
                        |w, c| {
                            w.visual.background = Some(c);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_gradient(&mut self, gradient: impl IntoProp<LinearGradient>) {
        self.styled = true;
        match gradient.into_prop() {
            Prop::Static(grad) => {
                self.needs_theme |= grad.is_themed();
                self.visual.gradient = Some(grad);
            }
            Prop::Reactive(getter) => {
                self.needs_theme = true;
                let initial = untracked(&getter);
                self.visual.gradient = Some(initial.clone());
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, LinearGradient>(
                        node,
                        initial,
                        getter,
                        |w, g| {
                            w.visual.gradient = Some(g);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_rounded(&mut self, radius: impl IntoProp<f64>) {
        match radius.into_prop() {
            Prop::Static(r) => {
                let r = sanitize_non_negative(r);
                self.visual.rounded = RoundedRectRadii::from_single_radius(r);
                self.styled |= r > 0.0;
            }
            Prop::Reactive(getter) => {
                self.styled = true;
                let initial = sanitize_non_negative(untracked(&getter));
                self.visual.rounded = RoundedRectRadii::from_single_radius(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_non_negative(getter()),
                        |w, r| {
                            w.visual.rounded = RoundedRectRadii::from_single_radius(r);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_rounded_radii(&mut self, radii: impl IntoProp<RoundedRectRadii>) {
        match radii.into_prop() {
            Prop::Static(r) => {
                let r = sanitize_radii(r);
                self.visual.rounded = r;
                self.styled |= !is_sharp_radii(r);
            }
            Prop::Reactive(getter) => {
                self.styled = true;
                let initial = sanitize_radii(untracked(&getter));
                self.visual.rounded = initial;
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, RoundedRectRadii>(
                        node,
                        initial,
                        move || sanitize_radii(getter()),
                        |w, r| {
                            w.visual.rounded = r;
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_border(&mut self, width: f64, color: impl IntoColorProp) {
        self.styled = true;
        let width = sanitize_non_negative(width);
        match color.into_color_prop() {
            Prop::Static(spec) => {
                self.needs_theme |= spec.is_themed();
                self.visual.border = Some((width, spec));
            }
            Prop::Reactive(getter) => {
                self.needs_theme = true;
                let initial = untracked(&getter);
                self.visual.border = Some((width, initial));
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, ColorSpec>(
                        node,
                        initial,
                        getter,
                        move |w, c| {
                            w.visual.border = Some((width, c));
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_shadow(&mut self, shadow: impl IntoShadowProp) {
        self.styled = true;
        match shadow.into_shadow_prop() {
            Prop::Static(spec) => {
                self.needs_theme |= spec.is_themed();
                self.visual.shadow = Some(spec);
            }
            Prop::Reactive(getter) => {
                self.needs_theme = true;
                let initial = untracked(&getter);
                self.visual.shadow = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, ShadowSpec>(
                        node,
                        initial,
                        getter,
                        |w, s| {
                            w.visual.shadow = Some(s);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_padding(&mut self, insets: impl Into<EdgeInsets>) {
        let insets = insets.into();
        self.dims.padding = insets;
        self.styled |= insets != EdgeInsets::ZERO;
    }

    pub(crate) fn set_width(&mut self, width: impl IntoProp<f64>) {
        self.styled = true;
        match width.into_prop() {
            Prop::Static(w) => self.dims.width = Some(sanitize_dim(w)),
            Prop::Reactive(getter) => {
                let initial = sanitize_dim(untracked(&getter));
                self.dims.width = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_dim(getter()),
                        |w, val| {
                            w.dims.width = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_height(&mut self, height: impl IntoProp<f64>) {
        self.styled = true;
        match height.into_prop() {
            Prop::Static(h) => self.dims.height = Some(sanitize_dim(h)),
            Prop::Reactive(getter) => {
                let initial = sanitize_dim(untracked(&getter));
                self.dims.height = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_dim(getter()),
                        |w, val| {
                            w.dims.height = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_min_width(&mut self, width: impl IntoProp<f64>) {
        self.styled = true;
        match width.into_prop() {
            Prop::Static(w) => self.dims.min_width = Some(sanitize_non_negative(w)),
            Prop::Reactive(getter) => {
                let initial = sanitize_non_negative(untracked(&getter));
                self.dims.min_width = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_non_negative(getter()),
                        |w, val| {
                            w.dims.min_width = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_min_height(&mut self, height: impl IntoProp<f64>) {
        self.styled = true;
        match height.into_prop() {
            Prop::Static(h) => self.dims.min_height = Some(sanitize_non_negative(h)),
            Prop::Reactive(getter) => {
                let initial = sanitize_non_negative(untracked(&getter));
                self.dims.min_height = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_non_negative(getter()),
                        |w, val| {
                            w.dims.min_height = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_max_width(&mut self, width: impl IntoProp<f64>) {
        self.styled = true;
        match width.into_prop() {
            Prop::Static(w) => self.dims.max_width = Some(sanitize_dim(w)),
            Prop::Reactive(getter) => {
                let initial = sanitize_dim(untracked(&getter));
                self.dims.max_width = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_dim(getter()),
                        |w, val| {
                            w.dims.max_width = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_max_height(&mut self, height: impl IntoProp<f64>) {
        self.styled = true;
        match height.into_prop() {
            Prop::Static(h) => self.dims.max_height = Some(sanitize_dim(h)),
            Prop::Reactive(getter) => {
                let initial = sanitize_dim(untracked(&getter));
                self.dims.max_height = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_dim(getter()),
                        |w, val| {
                            w.dims.max_height = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_alignment(&mut self, alignment: Alignment) {
        self.styled = true;
        self.dims.alignment = Some(alignment);
    }

    pub(crate) fn set_cursor(&mut self, cursor: CursorIcon) {
        self.styled = true;
        self.interaction_mut().cursor = Some(cursor);
    }

    pub(crate) fn set_focusable(&mut self, focusable: bool) {
        if focusable || self.interaction.is_some() {
            self.interaction_mut().focusable = focusable;
        }
        self.styled |= focusable;
    }

    pub(crate) fn set_semantics(&mut self, semantics: Semantics) {
        self.styled = true;
        self.semantics = Some(semantics);
    }

    pub(crate) fn set_on_click(&mut self, cb: impl FnMut() + 'static) {
        self.styled = true;
        self.interaction_mut().on_click = Some(Box::new(cb));
    }

    pub(crate) fn set_on_hover(&mut self, cb: impl FnMut(bool) + 'static) {
        self.styled = true;
        self.interaction_mut().on_hover = Some(Box::new(cb));
    }

    pub(crate) fn set_on_press(&mut self, cb: impl FnMut(bool) + 'static) {
        self.styled = true;
        self.interaction_mut().on_press = Some(Box::new(cb));
    }

    pub(crate) fn set_on_focus(&mut self, cb: impl FnMut(bool) + 'static) {
        self.styled = true;
        self.interaction_mut().on_focus = Some(Box::new(cb));
    }

    /// Mount a [`BoxWidget`] with an optional single child node.
    pub(crate) fn mount_with_child(self, cx: &mut MountCx<'_>, child: Option<NodeId>) -> NodeId {
        let theme = self.needs_theme.then(use_theme_store);
        let node = cx.create_node(BoxWidget::new(
            self.visual,
            self.dims,
            self.interaction,
            theme,
        ));
        if let Some(semantics) = self.semantics {
            cx.tree_mut().set_semantics(node, semantics);
        }
        if let Some(child_id) = child {
            cx.tree_mut().set_children(node, vec![child_id]);
        }
        for binder in self.binders {
            binder(node, cx);
        }
        node
    }

    /// Wrap `inner_node` in a [`BoxWidget`] only if any box style or handler is configured.
    ///
    /// Unstyled layout containers return `inner_node` directly with zero extra tree nodes.
    pub(crate) fn wrap_if_styled(self, cx: &mut MountCx<'_>, inner_node: NodeId) -> NodeId {
        if !self.styled {
            inner_node
        } else {
            self.mount_with_child(cx, Some(inner_node))
        }
    }
}

/// Shared visual decoration, box-model sizing, padding, cursor, and accessibility methods
/// for declarative containers ([`Container`](super::Container), [`Flex`](super::Flex),
/// [`Stack`](super::Stack), [`Wrap`](super::Wrap), [`ForEach`](super::ForEach),
/// [`ScrollView`](super::ScrollView)).
///
/// Methods preserve the concrete `Self` type so layout, styling, and `.child(...)` calls
/// chain in any order with zero wrapper nodes when unstyled.
pub trait Styled: Sized {
    /// Internal hook exposing this container's [`BoxStyle`].
    #[doc(hidden)]
    fn box_style_mut(&mut self) -> &mut BoxStyle;

    /// Set a static (`Color` / [`ColorToken`](opale_theme::ColorToken)) or reactive fill color.
    ///
    /// Theme tokens resolve at paint time with zero reactive effects; reactive updates
    /// invalidate only `PAINT`, skipping layout.
    fn background(mut self, color: impl IntoColorProp) -> Self {
        self.box_style_mut().set_background(color);
        self
    }

    /// Set a static or reactive bounds-relative [`LinearGradient`] background fill.
    ///
    /// Gradient stops may reference [`ColorToken`](opale_theme::ColorToken) values and
    /// hot-swap automatically on theme changes; reactive updates invalidate only `PAINT`.
    fn gradient(mut self, gradient: impl IntoProp<LinearGradient>) -> Self {
        self.box_style_mut().set_gradient(gradient);
        self
    }

    /// Set a static or reactive uniform corner radius in logical pixels (reactive updates only `PAINT`).
    fn rounded(mut self, radius: impl IntoProp<f64>) -> Self {
        self.box_style_mut().set_rounded(radius);
        self
    }

    /// Set static or reactive independent corner radii (`top_left`, `top_right`,
    /// `bottom_right`, `bottom_left`) in logical pixels (reactive updates only `PAINT`).
    fn rounded_radii(mut self, radii: impl IntoProp<RoundedRectRadii>) -> Self {
        self.box_style_mut().set_rounded_radii(radii);
        self
    }

    /// Set a static (`Color` / [`ColorToken`](opale_theme::ColorToken)) or reactive border.
    ///
    /// Reactive updates invalidate only `PAINT`.
    fn border(mut self, width: f64, color: impl IntoColorProp) -> Self {
        self.box_style_mut().set_border(width, color);
        self
    }

    /// Attach a static ([`BoxShadow`](opale_scene::BoxShadow) / [`Elevation`](opale_theme::Elevation))
    /// or reactive shadow.
    ///
    /// Reactive updates invalidate only `PAINT`.
    fn shadow(mut self, shadow: impl IntoShadowProp) -> Self {
        self.box_style_mut().set_shadow(shadow);
        self
    }

    /// Set inner padding inside this container's border (`f64`, `(h, v)`, or [`EdgeInsets`]).
    fn padding(mut self, insets: impl Into<EdgeInsets>) -> Self {
        self.box_style_mut().set_padding(insets);
        self
    }

    /// Set a static or reactive width in logical pixels (reactive updates `LAYOUT | PAINT`).
    fn width(mut self, width: impl IntoProp<f64>) -> Self {
        self.box_style_mut().set_width(width);
        self
    }

    /// Set a static or reactive height in logical pixels (reactive updates `LAYOUT | PAINT`).
    fn height(mut self, height: impl IntoProp<f64>) -> Self {
        self.box_style_mut().set_height(height);
        self
    }

    /// Set both fixed width and height in logical pixels.
    fn size(self, width: f64, height: f64) -> Self {
        self.width(width).height(height)
    }

    /// Set a static or reactive minimum width in logical pixels (reactive updates `LAYOUT | PAINT`).
    fn min_width(mut self, width: impl IntoProp<f64>) -> Self {
        self.box_style_mut().set_min_width(width);
        self
    }

    /// Set a static or reactive minimum height in logical pixels (reactive updates `LAYOUT | PAINT`).
    fn min_height(mut self, height: impl IntoProp<f64>) -> Self {
        self.box_style_mut().set_min_height(height);
        self
    }

    /// Set a static or reactive maximum width in logical pixels (reactive updates `LAYOUT | PAINT`).
    fn max_width(mut self, width: impl IntoProp<f64>) -> Self {
        self.box_style_mut().set_max_width(width);
        self
    }

    /// Set a static or reactive maximum height in logical pixels (reactive updates `LAYOUT | PAINT`).
    fn max_height(mut self, height: impl IntoProp<f64>) -> Self {
        self.box_style_mut().set_max_height(height);
        self
    }

    /// Expand horizontally to fill the parent's bounded maximum width.
    fn fill_width(self) -> Self {
        self.width(f64::INFINITY)
    }

    /// Expand vertically to fill the parent's bounded maximum height.
    fn fill_height(self) -> Self {
        self.height(f64::INFINITY)
    }

    /// Expand to fill the parent's bounded width and height.
    fn fill(self) -> Self {
        self.fill_width().fill_height()
    }

    /// Set the cursor icon shown while hovering this container.
    fn cursor(mut self, cursor: CursorIcon) -> Self {
        self.box_style_mut().set_cursor(cursor);
        self
    }

    /// Attach accessibility [`Semantics`] to this container node.
    fn semantics(mut self, semantics: Semantics) -> Self {
        self.box_style_mut().set_semantics(semantics);
        self
    }
}

/// Shared pointer and keyboard focus interaction methods for [`Styled`] containers.
pub trait Interactive: Styled {
    /// Allow this container to participate in keyboard focus navigation.
    fn focusable(mut self, focusable: bool) -> Self {
        self.box_style_mut().set_focusable(focusable);
        self
    }

    /// Register a primary-button click handler.
    fn on_click(mut self, cb: impl FnMut() + 'static) -> Self {
        self.box_style_mut().set_on_click(cb);
        self
    }

    /// Register a hover enter (`true`) / leave (`false`) handler.
    fn on_hover(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.box_style_mut().set_on_hover(cb);
        self
    }

    /// Register a primary-button press (`true`) / release (`false`) handler.
    fn on_press(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.box_style_mut().set_on_press(cb);
        self
    }

    /// Register a keyboard focus gain (`true`) / loss (`false`) handler.
    fn on_focus(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.box_style_mut().set_on_focus(cb);
        self
    }
}

/// A versatile declarative box container supporting background, border, shadow,
/// inner padding, sizing, child alignment, interaction callbacks, and reactive bindings.
#[derive(Default)]
pub struct Container {
    child: Option<AnyView>,
    style: BoxStyle,
}

/// Create an empty [`Container`] box. Attach an optional child with [`.child(...)`](Container::child).
pub fn container() -> Container {
    Container::default()
}

impl Container {
    /// Attach a single child view inside this container.
    pub fn child(mut self, child: impl View) -> Self {
        self.child = Some(child.into_any());
        self
    }

    /// Align the child inside this container's inner bounds.
    pub fn align(mut self, alignment: Alignment) -> Self {
        self.style.set_alignment(alignment);
        self
    }

    /// Center the child inside this container's inner bounds.
    pub fn align_center(self) -> Self {
        self.align(Alignment::CENTER)
    }
}

impl Styled for Container {
    fn box_style_mut(&mut self) -> &mut BoxStyle {
        &mut self.style
    }
}

impl Interactive for Container {}

impl View for Container {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let child_id = self.child.map(|child| child.mount(cx));
        self.style.mount_with_child(cx, child_id)
    }
}
