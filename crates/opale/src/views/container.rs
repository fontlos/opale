//! Declarative [`Container`] view and its retained `ContainerWidget`.

use std::any::Any;

use opale_core::{
    Alignment, BoxConstraints, CursorIcon, EdgeInsets, EventCx, EventPhase, LayoutCx, NodeId,
    PaintCx, Point, PointerButton, Rect, Semantics, Size, UiEvent, Widget,
};
use opale_scene::{BoxShadow, Color, RoundedRect};

use crate::prop::{IntoProp, Prop};
use crate::view::{EmptyView, MountCx, View};

type PaintBinder = Box<dyn FnOnce(NodeId, &MountCx<'_>)>;

/// Internal retained widget backing declarative [`Container`] views.
struct ContainerWidget {
    background: Option<Color>,
    corner_radius: f64,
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
        let rrect = RoundedRect::new(
            bounds.x0,
            bounds.y0,
            bounds.x1,
            bounds.y1,
            self.corner_radius,
        );

        if let Some(shadow) = self.shadow {
            cx.scene().box_shadow(rrect, shadow);
        }

        if let Some(bg) = self.background {
            if self.corner_radius > 0.0 {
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
            let stroke_rrect = RoundedRect::from_rect(inset, (self.corner_radius - half).max(0.0));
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

/// A versatile declarative container supporting background, border, shadow,
/// padding, sizing, alignment, interaction callbacks, and reactive bindings.
pub struct Container<V> {
    child: Option<V>,
    background: Option<Color>,
    corner_radius: f64,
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
    binders: Vec<PaintBinder>,
}

/// Create a [`Container`] wrapping `child`.
pub fn container<V: View>(child: V) -> Container<V> {
    Container {
        child: Some(child),
        background: None,
        corner_radius: 0.0,
        border: None,
        shadow: None,
        padding: EdgeInsets::ZERO,
        width: None,
        height: None,
        alignment: None,
        cursor: None,
        focusable: false,
        semantics: None,
        on_click: None,
        on_hover: None,
        on_press: None,
        binders: Vec::new(),
    }
}

/// Create an empty leaf [`Container`] (useful for styled boxes, dividers, icons, and indicators).
pub fn rect() -> Container<EmptyView> {
    Container {
        child: None,
        background: None,
        corner_radius: 0.0,
        border: None,
        shadow: None,
        padding: EdgeInsets::ZERO,
        width: None,
        height: None,
        alignment: None,
        cursor: None,
        focusable: false,
        semantics: None,
        on_click: None,
        on_hover: None,
        on_press: None,
        binders: Vec::new(),
    }
}

impl<V: View> Container<V> {
    /// Set a static or reactive fill color (reactive updates only `PAINT`, skipping layout).
    pub fn background(mut self, color: impl IntoProp<Color>) -> Self {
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
        self
    }

    /// Set a static or reactive corner radius in logical pixels (reactive updates only `PAINT`).
    pub fn corner_radius(mut self, radius: impl IntoProp<f64>) -> Self {
        match radius.into_prop() {
            Prop::Static(r) => {
                self.corner_radius = if r.is_finite() { r.max(0.0) } else { 0.0 };
            }
            Prop::Reactive(getter) => {
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint::<ContainerWidget, f64>(node, getter, |w, r| {
                        w.corner_radius = if r.is_finite() { r.max(0.0) } else { 0.0 };
                    });
                }));
            }
        }
        self
    }

    /// Set a static or reactive border color with `width` (reactive updates only `PAINT`).
    pub fn border(mut self, width: f64, color: impl IntoProp<Color>) -> Self {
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
        self
    }

    /// Attach a [`BoxShadow`] rendered behind the container.
    pub fn shadow(mut self, shadow: BoxShadow) -> Self {
        self.shadow = Some(shadow);
        self
    }

    /// Set uniform padding on all four edges.
    pub fn padding(mut self, value: f64) -> Self {
        self.padding = EdgeInsets::all(value);
        self
    }

    /// Set explicit [`EdgeInsets`] padding.
    pub fn padding_insets(mut self, insets: EdgeInsets) -> Self {
        self.padding = insets;
        self
    }

    /// Set a static or reactive width in logical pixels (reactive updates `LAYOUT | PAINT`).
    pub fn width(mut self, width: impl IntoProp<f64>) -> Self {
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
        self
    }

    /// Set a static or reactive height in logical pixels (reactive updates `LAYOUT | PAINT`).
    pub fn height(mut self, height: impl IntoProp<f64>) -> Self {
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
        self
    }

    /// Set both fixed width and height in logical pixels.
    pub fn size(self, width: f64, height: f64) -> Self {
        self.width(width).height(height)
    }

    /// Align the child inside the container's inner bounds.
    pub fn align(mut self, alignment: Alignment) -> Self {
        self.alignment = Some(alignment);
        self
    }

    /// Set the cursor icon shown while hovering this container.
    pub fn cursor(mut self, cursor: CursorIcon) -> Self {
        self.cursor = Some(cursor);
        self
    }

    /// Allow this container to participate in keyboard focus navigation.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// Attach accessibility [`Semantics`] to this container node.
    pub fn semantics(mut self, semantics: Semantics) -> Self {
        self.semantics = Some(semantics);
        self
    }

    /// Register a primary-button click handler.
    pub fn on_click(mut self, cb: impl FnMut() + 'static) -> Self {
        self.on_click = Some(Box::new(cb));
        self
    }

    /// Register a hover enter (`true`) / leave (`false`) handler.
    pub fn on_hover(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.on_hover = Some(Box::new(cb));
        self
    }

    /// Register a primary-button press (`true`) / release (`false`) handler.
    pub fn on_press(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.on_press = Some(Box::new(cb));
        self
    }
}

impl<V: View> View for Container<V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let widget = ContainerWidget {
            background: self.background,
            corner_radius: self.corner_radius,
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
        if let Some(child) = self.child {
            let child_id = child.mount(cx);
            cx.tree_mut().set_children(node, vec![child_id]);
        }
        for binder in self.binders {
            binder(node, cx);
        }
        node
    }
}
