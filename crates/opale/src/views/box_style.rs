//! Shared box-model configuration ([`BoxProps`]), builder ([`BoxStyle`]),
//! and builder method macro for declarative containers.

use opale_core::NodeId;
use opale_core::a11y::Semantics;
use opale_core::layout::{Alignment, EdgeInsets};
use opale_platform::command::CursorIcon;
use opale_scene::{BoxShadow, Color, Rect, RoundedRect, Scene};

use super::container::BoxWidget;
use crate::mount::MountCx;
use crate::prop::{IntoProp, Prop};

type PropBinder = Box<dyn FnOnce(NodeId, &MountCx<'_>)>;

/// Pure declarative box-model configuration shared between [`BoxStyle`] and [`BoxWidget`].
///
/// Runtime-only interaction state (such as `pressed`) stays strictly on [`BoxWidget`].
#[derive(Default)]
pub(super) struct BoxProps {
    pub(super) background: Option<Color>,
    pub(super) rounded: f64,
    pub(super) border: Option<(f64, Color)>,
    pub(super) shadow: Option<BoxShadow>,
    pub(super) padding: EdgeInsets,
    pub(super) width: Option<f64>,
    pub(super) height: Option<f64>,
    pub(super) min_width: Option<f64>,
    pub(super) min_height: Option<f64>,
    pub(super) max_width: Option<f64>,
    pub(super) max_height: Option<f64>,
    pub(super) alignment: Option<Alignment>,
    pub(super) cursor: Option<CursorIcon>,
    pub(super) focusable: bool,
    pub(super) on_click: Option<Box<dyn FnMut()>>,
    pub(super) on_hover: Option<Box<dyn FnMut(bool)>>,
    pub(super) on_press: Option<Box<dyn FnMut(bool)>>,
    pub(super) on_focus: Option<Box<dyn FnMut(bool)>>,
    pub(super) activate_on_key: bool,
}

/// Declarative box-model builder embedded by [`Container`](super::Container),
/// [`Flex`](super::Flex), [`Stack`](super::Stack), and [`ForEach`](super::ForEach).
#[derive(Default)]
pub(super) struct BoxStyle {
    props: BoxProps,
    styled: bool,
    semantics: Option<Semantics>,
    binders: Vec<PropBinder>,
}

impl BoxStyle {
    pub(super) fn set_background(&mut self, color: impl IntoProp<Color>) {
        self.styled = true;
        match color.into_prop() {
            Prop::Static(c) => self.props.background = Some(c),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint::<BoxWidget, Color>(node, getter, |w, c| {
                        w.props.background = Some(c);
                    });
                }));
            }
        }
    }

    pub(super) fn set_rounded(&mut self, radius: impl IntoProp<f64>) {
        match radius.into_prop() {
            Prop::Static(r) => {
                let r = if r.is_finite() { r.max(0.0) } else { 0.0 };
                self.props.rounded = r;
                self.styled |= r > 0.0;
            }
            Prop::Reactive(getter) => {
                self.styled = true;
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint::<BoxWidget, f64>(node, getter, |w, r| {
                        w.props.rounded = if r.is_finite() { r.max(0.0) } else { 0.0 };
                    });
                }));
            }
        }
    }

    pub(super) fn set_border(&mut self, width: f64, color: impl IntoProp<Color>) {
        self.styled = true;
        let width = sanitize_dim(width);
        match color.into_prop() {
            Prop::Static(c) => self.props.border = Some((width, c)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint::<BoxWidget, Color>(node, getter, move |w, c| {
                        w.props.border = Some((width, c));
                    });
                }));
            }
        }
    }

    pub(super) fn set_dynamic_border(&mut self, read: impl Fn() -> Option<(f64, Color)> + 'static) {
        self.styled = true;
        self.binders.push(Box::new(move |node, cx| {
            cx.bind_paint::<BoxWidget, Option<(f64, Color)>>(node, read, |w, next| {
                w.props.border = next.map(|(width, color)| (sanitize_dim(width), color));
            });
        }));
    }

    pub(super) fn set_shadow(&mut self, shadow: impl IntoProp<BoxShadow>) {
        self.styled = true;
        match shadow.into_prop() {
            Prop::Static(s) => self.props.shadow = Some(s),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint::<BoxWidget, BoxShadow>(node, getter, |w, s| {
                        w.props.shadow = Some(s);
                    });
                }));
            }
        }
    }

    pub(super) fn set_padding(&mut self, insets: impl Into<EdgeInsets>) {
        let insets = insets.into();
        self.props.padding = insets;
        self.styled |= insets != EdgeInsets::ZERO;
    }

    pub(super) fn set_width(&mut self, width: impl IntoProp<f64>) {
        self.styled = true;
        match width.into_prop() {
            Prop::Static(w) => self.props.width = Some(sanitize_dim(w)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout::<BoxWidget, f64>(node, getter, |w, val| {
                        w.props.width = Some(sanitize_dim(val));
                    });
                }));
            }
        }
    }

    pub(super) fn set_height(&mut self, height: impl IntoProp<f64>) {
        self.styled = true;
        match height.into_prop() {
            Prop::Static(h) => self.props.height = Some(sanitize_dim(h)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout::<BoxWidget, f64>(node, getter, |w, val| {
                        w.props.height = Some(sanitize_dim(val));
                    });
                }));
            }
        }
    }

    pub(super) fn set_min_width(&mut self, width: impl IntoProp<f64>) {
        self.styled = true;
        match width.into_prop() {
            Prop::Static(w) => self.props.min_width = Some(sanitize_finite_dim(w)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout::<BoxWidget, f64>(node, getter, |w, val| {
                        w.props.min_width = Some(sanitize_finite_dim(val));
                    });
                }));
            }
        }
    }

    pub(super) fn set_min_height(&mut self, height: impl IntoProp<f64>) {
        self.styled = true;
        match height.into_prop() {
            Prop::Static(h) => self.props.min_height = Some(sanitize_finite_dim(h)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout::<BoxWidget, f64>(node, getter, |w, val| {
                        w.props.min_height = Some(sanitize_finite_dim(val));
                    });
                }));
            }
        }
    }

    pub(super) fn set_max_width(&mut self, width: impl IntoProp<f64>) {
        self.styled = true;
        match width.into_prop() {
            Prop::Static(w) => self.props.max_width = Some(sanitize_dim(w)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout::<BoxWidget, f64>(node, getter, |w, val| {
                        w.props.max_width = Some(sanitize_dim(val));
                    });
                }));
            }
        }
    }

    pub(super) fn set_max_height(&mut self, height: impl IntoProp<f64>) {
        self.styled = true;
        match height.into_prop() {
            Prop::Static(h) => self.props.max_height = Some(sanitize_dim(h)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout::<BoxWidget, f64>(node, getter, |w, val| {
                        w.props.max_height = Some(sanitize_dim(val));
                    });
                }));
            }
        }
    }

    pub(super) fn set_alignment(&mut self, alignment: Alignment) {
        self.styled = true;
        self.props.alignment = Some(alignment);
    }

    pub(super) fn set_cursor(&mut self, cursor: CursorIcon) {
        self.styled = true;
        self.props.cursor = Some(cursor);
    }

    pub(super) fn set_focusable(&mut self, focusable: bool) {
        self.props.focusable = focusable;
        self.styled |= focusable;
    }

    pub(super) fn set_semantics(&mut self, semantics: Semantics) {
        self.styled = true;
        self.semantics = Some(semantics);
    }

    pub(super) fn set_on_click(&mut self, cb: impl FnMut() + 'static) {
        self.styled = true;
        self.props.on_click = Some(Box::new(cb));
    }

    pub(super) fn set_on_hover(&mut self, cb: impl FnMut(bool) + 'static) {
        self.styled = true;
        self.props.on_hover = Some(Box::new(cb));
    }

    pub(super) fn set_on_press(&mut self, cb: impl FnMut(bool) + 'static) {
        self.styled = true;
        self.props.on_press = Some(Box::new(cb));
    }

    pub(super) fn set_on_focus(&mut self, cb: impl FnMut(bool) + 'static) {
        self.styled = true;
        self.props.on_focus = Some(Box::new(cb));
    }

    pub(super) fn set_activate_on_key(&mut self, enabled: bool) {
        self.props.activate_on_key = enabled;
        self.styled |= enabled;
    }

    /// Mount a [`BoxWidget`] with an optional single child node.
    pub(super) fn mount_with_child(self, cx: &mut MountCx<'_>, child: Option<NodeId>) -> NodeId {
        let node = cx.create_node(BoxWidget::new(self.props));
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
    pub(super) fn wrap_if_styled(self, cx: &mut MountCx<'_>, inner_node: NodeId) -> NodeId {
        if !self.styled {
            inner_node
        } else {
            self.mount_with_child(cx, Some(inner_node))
        }
    }
}

/// Generate shared inherent box-model builder methods delegating to `self.style`.
macro_rules! impl_box_style_methods {
    () => {
        /// Set a static or reactive fill color (reactive updates only `PAINT`, skipping layout).
        pub fn background(
            mut self,
            color: impl $crate::prop::IntoProp<opale_scene::Color>,
        ) -> Self {
            self.style.set_background(color);
            self
        }

        /// Set a static or reactive corner radius in logical pixels (reactive updates only `PAINT`).
        pub fn rounded(mut self, radius: impl $crate::prop::IntoProp<f64>) -> Self {
            self.style.set_rounded(radius);
            self
        }

        /// Set a static or reactive border color with `width` (reactive updates only `PAINT`).
        pub fn border(
            mut self,
            width: f64,
            color: impl $crate::prop::IntoProp<opale_scene::Color>,
        ) -> Self {
            self.style.set_border(width, color);
            self
        }

        /// Attach a static or reactive [`BoxShadow`](crate::style::BoxShadow) rendered behind this container (reactive updates only `PAINT`).
        pub fn shadow(
            mut self,
            shadow: impl $crate::prop::IntoProp<opale_scene::BoxShadow>,
        ) -> Self {
            self.style.set_shadow(shadow);
            self
        }

        /// Set inner padding inside this container's border (`f64`, `(h, v)`, or [`EdgeInsets`](crate::layout::EdgeInsets)).
        pub fn padding(mut self, insets: impl Into<opale_core::layout::EdgeInsets>) -> Self {
            self.style.set_padding(insets);
            self
        }

        /// Set a static or reactive width in logical pixels (reactive updates `LAYOUT | PAINT`).
        pub fn width(mut self, width: impl $crate::prop::IntoProp<f64>) -> Self {
            self.style.set_width(width);
            self
        }

        /// Set a static or reactive height in logical pixels (reactive updates `LAYOUT | PAINT`).
        pub fn height(mut self, height: impl $crate::prop::IntoProp<f64>) -> Self {
            self.style.set_height(height);
            self
        }

        /// Set both fixed width and height in logical pixels.
        pub fn size(self, width: f64, height: f64) -> Self {
            self.width(width).height(height)
        }

        /// Set a static or reactive minimum width in logical pixels (reactive updates `LAYOUT | PAINT`).
        pub fn min_width(mut self, width: impl $crate::prop::IntoProp<f64>) -> Self {
            self.style.set_min_width(width);
            self
        }

        /// Set a static or reactive minimum height in logical pixels (reactive updates `LAYOUT | PAINT`).
        pub fn min_height(mut self, height: impl $crate::prop::IntoProp<f64>) -> Self {
            self.style.set_min_height(height);
            self
        }

        /// Set a static or reactive maximum width in logical pixels (reactive updates `LAYOUT | PAINT`).
        pub fn max_width(mut self, width: impl $crate::prop::IntoProp<f64>) -> Self {
            self.style.set_max_width(width);
            self
        }

        /// Set a static or reactive maximum height in logical pixels (reactive updates `LAYOUT | PAINT`).
        pub fn max_height(mut self, height: impl $crate::prop::IntoProp<f64>) -> Self {
            self.style.set_max_height(height);
            self
        }

        /// Expand horizontally to fill the parent's bounded maximum width.
        pub fn fill_width(self) -> Self {
            self.width(f64::INFINITY)
        }

        /// Expand vertically to fill the parent's bounded maximum height.
        pub fn fill_height(self) -> Self {
            self.height(f64::INFINITY)
        }

        /// Expand to fill the parent's bounded width and height.
        pub fn fill(self) -> Self {
            self.fill_width().fill_height()
        }

        /// Set the cursor icon shown while hovering this container.
        pub fn cursor(mut self, cursor: opale_platform::command::CursorIcon) -> Self {
            self.style.set_cursor(cursor);
            self
        }

        /// Allow this container to participate in keyboard focus navigation.
        pub fn focusable(mut self, focusable: bool) -> Self {
            self.style.set_focusable(focusable);
            self
        }

        /// Attach accessibility [`Semantics`](crate::a11y::Semantics) to this container node.
        pub fn semantics(mut self, semantics: opale_core::a11y::Semantics) -> Self {
            self.style.set_semantics(semantics);
            self
        }

        /// Register a primary-button click handler.
        pub fn on_click(mut self, cb: impl FnMut() + 'static) -> Self {
            self.style.set_on_click(cb);
            self
        }

        /// Register a hover enter (`true`) / leave (`false`) handler.
        pub fn on_hover(mut self, cb: impl FnMut(bool) + 'static) -> Self {
            self.style.set_on_hover(cb);
            self
        }

        /// Register a primary-button press (`true`) / release (`false`) handler.
        pub fn on_press(mut self, cb: impl FnMut(bool) + 'static) -> Self {
            self.style.set_on_press(cb);
            self
        }
    };
}

pub(super) use impl_box_style_methods;

// 绘制统一的圆角矩形盒子 (可选投影 + 填充 + 向内缩半线宽描边), 供 Container 与 TextInput 复用.
pub(super) fn paint_rounded_box(
    scene: &mut Scene,
    bounds: Rect,
    rounded: f64,
    shadow: Option<BoxShadow>,
    background: Option<Color>,
    border: Option<(f64, Color)>,
) {
    let rrect = RoundedRect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1, rounded);

    if let Some(shadow) = shadow {
        scene.box_shadow(rrect, shadow);
    }

    if let Some(bg) = background {
        if rounded > 0.0 {
            scene.fill_rounded_rect(rrect, bg);
        } else {
            scene.fill_rect(bounds, bg);
        }
    }

    if let Some((width, color)) = border
        && width > 0.0
    {
        // 描边向内缩半个线宽, 避免裁切边缘发虚.
        let half = width * 0.5;
        let inset = Rect::new(
            bounds.x0 + half,
            bounds.y0 + half,
            (bounds.x1 - half).max(bounds.x0 + half),
            (bounds.y1 - half).max(bounds.y0 + half),
        );
        let stroke_rrect = RoundedRect::from_rect(inset, (rounded - half).max(0.0));
        scene.stroke_rounded_rect(stroke_rrect, width, color);
    }
}

fn sanitize_dim(v: f64) -> f64 {
    if v.is_nan() { 0.0 } else { v.max(0.0) }
}

fn sanitize_finite_dim(v: f64) -> f64 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}
