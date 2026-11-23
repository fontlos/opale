//! Shared box-model styling (`BoxStyle`), [`Container`] view, and its retained `ContainerWidget`.

use std::any::Any;

use opale_core::{
    Alignment, BoxConstraints, CursorIcon, EdgeInsets, EventCx, EventPhase, LayoutCx, NodeId,
    PaintCx, Point, PointerButton, Rect, Semantics, Size, UiEvent, Widget,
};
use opale_scene::{BoxShadow, Color, RoundedRect};

use crate::mount::{AnyView, MountCx, View};
use crate::prop::{IntoProp, Prop};

type PropBinder = Box<dyn FnOnce(NodeId, &MountCx<'_>)>;

/// Internal retained widget backing declarative [`Container`] and styled layout containers.
pub(crate) struct ContainerWidget {
    background: Option<Color>,
    rounded: f64,
    border: Option<(f64, Color)>,
    shadow: Option<BoxShadow>,
    padding: EdgeInsets,
    width: Option<f64>,
    height: Option<f64>,
    alignment: Option<Alignment>,
    cursor: Option<CursorIcon>,
    focusable: bool,
    on_click: Option<Box<dyn FnMut()>>,
    on_hover: Option<Box<dyn FnMut(bool)>>,
    on_press: Option<Box<dyn FnMut(bool)>>,
    pressed: bool,
}

impl Widget for ContainerWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let min_w = self
            .width
            .map_or(bc.min().width, |w| w.clamp(bc.min().width, bc.max().width));
        let max_w = self
            .width
            .map_or(bc.max().width, |w| w.clamp(bc.min().width, bc.max().width));
        let min_h = self.height.map_or(bc.min().height, |h| {
            h.clamp(bc.min().height, bc.max().height)
        });
        let max_h = self.height.map_or(bc.max().height, |h| {
            h.clamp(bc.min().height, bc.max().height)
        });

        let own_bc = BoxConstraints::new(Size::new(min_w, min_h), Size::new(max_w, max_h));
        let inner_bc = own_bc.deflate(self.padding);
        let child_bc = if self.alignment.is_some() {
            inner_bc.loosen()
        } else {
            inner_bc
        };

        let children = cx.children();
        let mut content = Size::ZERO;
        for &child in &children {
            let sz = cx.layout_child(child, child_bc);
            content.width = content.width.max(sz.width);
            content.height = content.height.max(sz.height);
        }

        let natural = if children.is_empty() {
            own_bc.fill_or(Size::new(
                self.width.unwrap_or(0.0),
                self.height.unwrap_or(0.0),
            ))
        } else if self.alignment.is_some() {
            own_bc.fill_or(Size::new(
                content.width + self.padding.horizontal(),
                content.height + self.padding.vertical(),
            ))
        } else {
            own_bc.constrain(Size::new(
                content.width + self.padding.horizontal(),
                content.height + self.padding.vertical(),
            ))
        };

        let inner_area = Size::new(
            (natural.width - self.padding.horizontal()).max(0.0),
            (natural.height - self.padding.vertical()).max(0.0),
        );

        for child in children {
            let child_size = cx.child_size(child);
            let offset = self
                .alignment
                .map_or(Point::ZERO, |align| align.position(inner_area, child_size));
            cx.place_child(
                child,
                Point::new(self.padding.left + offset.x, self.padding.top + offset.y),
            );
        }

        natural
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        let rrect = RoundedRect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1, self.rounded);

        if let Some(shadow) = self.shadow {
            cx.scene().box_shadow(rrect, shadow);
        }

        if let Some(bg) = self.background {
            if self.rounded > 0.0 {
                cx.scene().fill_rounded_rect(rrect, bg);
            } else {
                cx.scene().fill_rect(bounds, bg);
            }
        }

        if let Some((width, color)) = self.border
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
            let stroke_rrect = RoundedRect::from_rect(inset, (self.rounded - half).max(0.0));
            cx.scene().stroke_rounded_rect(stroke_rrect, width, color);
        }
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        let interactive = self.on_click.is_some()
            || self.on_hover.is_some()
            || self.on_press.is_some()
            || self.cursor.is_some()
            || self.background.is_some()
            || self.border.is_some();
        interactive && bounds.contains(point)
    }

    fn focusable(&self) -> bool {
        self.focusable
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        if cx.phase() != EventPhase::Target {
            return;
        }
        match event {
            UiEvent::PointerEnter { .. } => {
                if let Some(cursor) = self.cursor {
                    cx.set_cursor(cursor);
                }
                if let Some(cb) = self.on_hover.as_mut() {
                    cb(true);
                }
            }
            UiEvent::PointerLeave { .. } => {
                if self.cursor.is_some() {
                    cx.set_cursor(CursorIcon::Default);
                }
                if let Some(cb) = self.on_hover.as_mut() {
                    cb(false);
                }
            }
            UiEvent::PointerDown {
                pointer,
                button: PointerButton::Left,
                ..
            } => {
                if self.on_click.is_some() || self.on_press.is_some() {
                    self.pressed = true;
                    cx.capture_pointer(*pointer);
                    if self.focusable {
                        cx.request_focus();
                    }
                    if let Some(cb) = self.on_press.as_mut() {
                        cb(true);
                    }
                    cx.stop_propagation();
                }
            }
            UiEvent::PointerUp {
                button: PointerButton::Left,
                position,
                ..
            } if self.pressed => {
                self.pressed = false;
                if let Some(cb) = self.on_press.as_mut() {
                    cb(false);
                }
                if cx.bounds().contains(*position)
                    && let Some(cb) = self.on_click.as_mut()
                {
                    cb();
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Shared box-model style and interaction configuration embedded by declarative containers.
#[derive(Default)]
pub(crate) struct BoxStyle {
    background: Option<Color>,
    rounded: f64,
    border: Option<(f64, Color)>,
    shadow: Option<BoxShadow>,
    padding: EdgeInsets,
    width: Option<f64>,
    height: Option<f64>,
    alignment: Option<Alignment>,
    cursor: Option<CursorIcon>,
    focusable: bool,
    semantics: Option<Semantics>,
    on_click: Option<Box<dyn FnMut()>>,
    on_hover: Option<Box<dyn FnMut(bool)>>,
    on_press: Option<Box<dyn FnMut(bool)>>,
    binders: Vec<PropBinder>,
}

impl BoxStyle {
    pub(crate) fn is_empty(&self) -> bool {
        self.background.is_none()
            && self.rounded == 0.0
            && self.border.is_none()
            && self.shadow.is_none()
            && self.padding == EdgeInsets::ZERO
            && self.width.is_none()
            && self.height.is_none()
            && self.alignment.is_none()
            && self.cursor.is_none()
            && !self.focusable
            && self.semantics.is_none()
            && self.on_click.is_none()
            && self.on_hover.is_none()
            && self.on_press.is_none()
            && self.binders.is_empty()
    }

    pub(crate) fn set_background(&mut self, color: impl IntoProp<Color>) {
        match color.into_prop() {
            Prop::Static(c) => self.background = Some(c),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint::<ContainerWidget, Color>(node, getter, |w, c| {
                        w.background = Some(c);
                    });
                }));
            }
        }
    }

    pub(crate) fn set_rounded(&mut self, radius: impl IntoProp<f64>) {
        match radius.into_prop() {
            Prop::Static(r) => {
                self.rounded = if r.is_finite() { r.max(0.0) } else { 0.0 };
            }
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint::<ContainerWidget, f64>(node, getter, |w, r| {
                        w.rounded = if r.is_finite() { r.max(0.0) } else { 0.0 };
                    });
                }));
            }
        }
    }

    pub(crate) fn set_border(&mut self, width: f64, color: impl IntoProp<Color>) {
        let width = width.max(0.0);
        match color.into_prop() {
            Prop::Static(c) => self.border = Some((width, c)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint::<ContainerWidget, Color>(node, getter, move |w, c| {
                        w.border = Some((width, c));
                    });
                }));
            }
        }
    }

    pub(crate) fn set_shadow(&mut self, shadow: BoxShadow) {
        self.shadow = Some(shadow);
    }

    pub(crate) fn set_padding(&mut self, insets: impl Into<EdgeInsets>) {
        self.padding = insets.into();
    }

    pub(crate) fn set_width(&mut self, width: impl IntoProp<f64>) {
        match width.into_prop() {
            Prop::Static(w) => self.width = Some(w.max(0.0)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout::<ContainerWidget, f64>(node, getter, |w, val| {
                        w.width = Some(val.max(0.0));
                    });
                }));
            }
        }
    }

    pub(crate) fn set_height(&mut self, height: impl IntoProp<f64>) {
        match height.into_prop() {
            Prop::Static(h) => self.height = Some(h.max(0.0)),
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout::<ContainerWidget, f64>(node, getter, |w, val| {
                        w.height = Some(val.max(0.0));
                    });
                }));
            }
        }
    }

    pub(crate) fn set_alignment(&mut self, alignment: Alignment) {
        self.alignment = Some(alignment);
    }

    pub(crate) fn set_cursor(&mut self, cursor: CursorIcon) {
        self.cursor = Some(cursor);
    }

    pub(crate) fn set_focusable(&mut self, focusable: bool) {
        self.focusable = focusable;
    }

    pub(crate) fn set_semantics(&mut self, semantics: Semantics) {
        self.semantics = Some(semantics);
    }

    pub(crate) fn set_on_click(&mut self, cb: impl FnMut() + 'static) {
        self.on_click = Some(Box::new(cb));
    }

    pub(crate) fn set_on_hover(&mut self, cb: impl FnMut(bool) + 'static) {
        self.on_hover = Some(Box::new(cb));
    }

    pub(crate) fn set_on_press(&mut self, cb: impl FnMut(bool) + 'static) {
        self.on_press = Some(Box::new(cb));
    }

    /// Mount a [`ContainerWidget`] with an optional single child node.
    pub(crate) fn mount_with_child(self, cx: &mut MountCx<'_>, child: Option<NodeId>) -> NodeId {
        let widget = ContainerWidget {
            background: self.background,
            rounded: self.rounded,
            border: self.border,
            shadow: self.shadow,
            padding: self.padding,
            width: self.width,
            height: self.height,
            alignment: self.alignment,
            cursor: self.cursor,
            focusable: self.focusable,
            on_click: self.on_click,
            on_hover: self.on_hover,
            on_press: self.on_press,
            pressed: false,
        };
        let node = cx.create_node(widget);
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

    /// Wrap `inner_node` in a [`ContainerWidget`] only if any box style or handler is configured.
    ///
    /// Unstyled layout containers return `inner_node` directly with zero extra tree nodes.
    pub(crate) fn wrap_if_styled(self, cx: &mut MountCx<'_>, inner_node: NodeId) -> NodeId {
        if self.is_empty() {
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

        /// Attach a [`BoxShadow`](crate::style::BoxShadow) rendered behind this container.
        pub fn shadow(mut self, shadow: opale_scene::BoxShadow) -> Self {
            self.style.set_shadow(shadow);
            self
        }

        /// Set inner padding inside this container's border (`f64`, `(h, v)`, or [`EdgeInsets`](crate::style::EdgeInsets)).
        pub fn padding(mut self, insets: impl Into<opale_core::EdgeInsets>) -> Self {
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

        /// Set the cursor icon shown while hovering this container.
        pub fn cursor(mut self, cursor: opale_core::CursorIcon) -> Self {
            self.style.set_cursor(cursor);
            self
        }

        /// Allow this container to participate in keyboard focus navigation.
        pub fn focusable(mut self, focusable: bool) -> Self {
            self.style.set_focusable(focusable);
            self
        }

        /// Attach accessibility [`Semantics`](crate::a11y::Semantics) to this container node.
        pub fn semantics(mut self, semantics: opale_core::Semantics) -> Self {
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

pub(crate) use impl_box_style_methods;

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

/// Semantic alias for an empty leaf [`Container`] (useful for styled bars, dots, dividers, and icons).
pub fn rect() -> Container {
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

    impl_box_style_methods!();
}

impl View for Container {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let child_id = self.child.map(|child| child.mount(cx));
        self.style.mount_with_child(cx, child_id)
    }
}
