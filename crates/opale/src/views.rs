//! Built-in declarative views, reactive `Container`, and dynamic `Show` / `ForEach`.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;

use opale_core::{
    Align, Alignment, BoxConstraints, Clip, CrossAxisAlignment, CursorIcon, EdgeInsets, EventCx,
    EventPhase, Expanded, Flex, LayoutCx, MainAxisAlignment, NodeId, Padding, PaintCx, Point,
    PointerButton, Rect, Role, Semantics, Size, SizedBox, Stack, UiEvent, Widget,
};
use opale_reactive::ScopeId;
use opale_scene::{BoxShadow, Color, RoundedRect};

use crate::prop::{IntoProp, Prop};
use crate::view::{EmptyView, MountCx, View, ViewSequence};

type PaintBinder = Box<dyn FnOnce(NodeId, &MountCx<'_>)>;
type NodeSlot = Rc<RefCell<Option<NodeId>>>;
type MountedBranch = (ScopeId, NodeSlot);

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

/// Declarative horizontal or vertical [`Flex`] view builder.
pub struct FlexView<S> {
    flex: Flex,
    children: S,
}

/// Create a horizontal `Row` view.
pub fn row<S: ViewSequence>(children: S) -> FlexView<S> {
    FlexView {
        flex: Flex::row(),
        children,
    }
}

/// Create a vertical `Column` view.
pub fn column<S: ViewSequence>(children: S) -> FlexView<S> {
    FlexView {
        flex: Flex::column(),
        children,
    }
}

impl<S: ViewSequence> FlexView<S> {
    /// Set spacing between consecutive children along the main axis.
    pub fn gap(mut self, gap: f64) -> Self {
        self.flex = self.flex.gap(gap);
        self
    }

    /// Set main-axis alignment.
    pub fn main_axis_alignment(mut self, alignment: MainAxisAlignment) -> Self {
        self.flex = self.flex.main_axis_alignment(alignment);
        self
    }

    /// Set cross-axis alignment.
    pub fn cross_axis_alignment(mut self, alignment: CrossAxisAlignment) -> Self {
        self.flex = self.flex.cross_axis_alignment(alignment);
        self
    }
}

impl<S: ViewSequence> View for FlexView<S> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let node = cx.create_node(self.flex);
        let child_ids = self.children.mount_all(cx);
        cx.tree_mut().set_children(node, child_ids);
        node
    }
}

/// Declarative overlay [`Stack`] view builder.
pub struct StackView<S> {
    stack: Stack,
    children: S,
}

/// Create an overlay `Stack` view.
pub fn stack<S: ViewSequence>(children: S) -> StackView<S> {
    StackView {
        stack: Stack::new(),
        children,
    }
}

impl<S: ViewSequence> StackView<S> {
    /// Set child alignment inside the stack bounds.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.stack = self.stack.alignment(alignment);
        self
    }
}

impl<S: ViewSequence> View for StackView<S> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let node = cx.create_node(self.stack);
        let child_ids = self.children.mount_all(cx);
        cx.tree_mut().set_children(node, child_ids);
        node
    }
}

/// Wrap `child` in a [`Padding`] view.
pub fn padding<V: View>(insets: EdgeInsets, child: V) -> impl View {
    WrapperView {
        widget: Padding::new(insets),
        child,
    }
}

/// Wrap `child` in a fixed-size [`SizedBox`] view.
pub fn sized_box<V: View>(width: f64, height: f64, child: V) -> impl View {
    WrapperView {
        widget: SizedBox::exact(width, height),
        child,
    }
}

/// Wrap `child` in an [`Align`] view.
pub fn align<V: View>(alignment: Alignment, child: V) -> impl View {
    WrapperView {
        widget: Align::new(alignment),
        child,
    }
}

/// Wrap `child` in an [`Expanded`] view for proportional sizing inside [`row`] / [`column`].
pub fn expanded<V: View>(flex: f64, child: V) -> impl View {
    WrapperView {
        widget: Expanded::new(flex),
        child,
    }
}

/// Create a flexible empty spacer claiming remaining main-axis space inside [`row`] / [`column`].
pub fn spacer() -> impl View {
    expanded(1.0, EmptyView)
}

/// Wrap `child` in a bounds-clipping [`Clip`] view.
pub fn clip<V: View>(child: V) -> impl View {
    WrapperView {
        widget: Clip::new(),
        child,
    }
}

struct WrapperView<W, V> {
    widget: W,
    child: V,
}

impl<W: Widget + 'static, V: View> View for WrapperView<W, V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let node = cx.create_node(self.widget);
        let child_id = self.child.mount(cx);
        cx.tree_mut().set_children(node, vec![child_id]);
        node
    }
}

/// Transparent single-slot host widget used by [`Show`].
struct SlotWidget;

impl Widget for SlotWidget {
    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }
}

/// Conditional view that mounts `builder` in a child [`ScopeId`] when `cond` is `true`,
/// and disposes the branch scope and subtree cleanly when `cond` turns `false`.
pub struct Show<C, B, V> {
    cond: C,
    builder: B,
    _marker: std::marker::PhantomData<fn() -> V>,
}

/// Create a conditional reactive [`Show`] view.
pub fn show<C, B, V>(cond: C, builder: B) -> Show<C, B, V>
where
    C: Fn() -> bool + 'static,
    B: Fn() -> V + 'static,
    V: View,
{
    Show {
        cond,
        builder,
        _marker: std::marker::PhantomData,
    }
}

impl<C, B, V> View for Show<C, B, V>
where
    C: Fn() -> bool + 'static,
    B: Fn() -> V + 'static,
    V: View,
{
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let slot_id = cx.create_node(SlotWidget);
        let parent_scope = cx.scope();
        let patches = cx.patches();
        let builder = Rc::new(self.builder);
        let active: Rc<RefCell<Option<MountedBranch>>> = Rc::new(RefCell::new(None));

        parent_scope.effect(move || {
            let visible = (self.cond)();
            let is_currently_visible = active.borrow().is_some();
            if visible == is_currently_visible {
                return;
            }

            if visible {
                let branch_scope = parent_scope.child();
                let mounted_node = Rc::new(RefCell::new(None));
                *active.borrow_mut() = Some((branch_scope, Rc::clone(&mounted_node)));

                let builder_fn = Rc::clone(&builder);
                let patches_for_mount = Rc::clone(&patches);
                patches.borrow_mut().mutate_tree(move |tree| {
                    if !branch_scope.is_alive() {
                        return;
                    }
                    let view = builder_fn();
                    let mut sub_cx = MountCx::new(tree, branch_scope, patches_for_mount);
                    let child_id = view.mount(&mut sub_cx);
                    *mounted_node.borrow_mut() = Some(child_id);
                    tree.set_children(slot_id, vec![child_id]);
                });
            } else if let Some((old_scope, old_node)) = active.borrow_mut().take() {
                // 先销毁分支 ScopeId, 立刻取消所有子 Effect 并执行 on_cleanup.
                old_scope.dispose();
                patches.borrow_mut().mutate_tree(move |tree| {
                    tree.set_children(slot_id, Vec::new());
                    if let Some(node_id) = old_node.borrow_mut().take() {
                        tree.remove_subtree(node_id);
                    }
                });
            }
        });

        slot_id
    }
}

/// Keyed dynamic list view that reconciles items, reusing surviving `(NodeId, ScopeId)` pairs
/// and disposing removed items cleanly.
pub struct ForEach<I, KFn, B, T, K, V> {
    flex: Flex,
    items: I,
    key_fn: KFn,
    builder: B,
    _marker: std::marker::PhantomData<fn(T) -> (K, V)>,
}

/// Create a keyed reactive [`ForEach`] view (defaults to vertical `Column`, customizable via `.row()` / `.gap()`).
pub fn for_each<I, KFn, B, T, K, V>(
    items: I,
    key_fn: KFn,
    builder: B,
) -> ForEach<I, KFn, B, T, K, V>
where
    I: Fn() -> Vec<T> + 'static,
    KFn: Fn(&T) -> K + 'static,
    B: Fn(T) -> V + 'static,
    T: 'static,
    K: Eq + Hash + Clone + 'static,
    V: View,
{
    ForEach {
        flex: Flex::column(),
        items,
        key_fn,
        builder,
        _marker: std::marker::PhantomData,
    }
}

impl<I, KFn, B, T, K, V> ForEach<I, KFn, B, T, K, V> {
    /// Lay out reconciled items horizontally (`Row`).
    pub fn horizontal(mut self) -> Self {
        self.flex = Flex::row();
        self
    }

    /// Set spacing between consecutive items.
    pub fn gap(mut self, gap: f64) -> Self {
        self.flex = self.flex.gap(gap);
        self
    }

    /// Set main-axis alignment.
    pub fn main_axis_alignment(mut self, alignment: MainAxisAlignment) -> Self {
        self.flex = self.flex.main_axis_alignment(alignment);
        self
    }

    /// Set cross-axis alignment.
    pub fn cross_axis_alignment(mut self, alignment: CrossAxisAlignment) -> Self {
        self.flex = self.flex.cross_axis_alignment(alignment);
        self
    }
}

impl<I, KFn, B, T, K, V> View for ForEach<I, KFn, B, T, K, V>
where
    I: Fn() -> Vec<T> + 'static,
    KFn: Fn(&T) -> K + 'static,
    B: Fn(T) -> V + 'static,
    T: 'static,
    K: Eq + Hash + Clone + 'static,
    V: View,
{
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let host_id = cx.create_node(self.flex);
        let parent_scope = cx.scope();
        let patches = cx.patches();
        let builder = Rc::new(self.builder);
        let entries: Rc<RefCell<HashMap<K, MountedBranch>>> = Rc::new(RefCell::new(HashMap::new()));

        parent_scope.effect(move || {
            let next_items = (self.items)();
            let mut seen = HashSet::with_capacity(next_items.len());
            let mut ordered_cells: Vec<NodeSlot> = Vec::with_capacity(next_items.len());
            let mut to_mount: Vec<(ScopeId, T, NodeSlot)> = Vec::new();

            {
                let mut map = entries.borrow_mut();
                for item in next_items {
                    let key = (self.key_fn)(&item);
                    if !seen.insert(key.clone()) {
                        continue;
                    }
                    if let Some((_, existing_cell)) = map.get(&key) {
                        // 已存在的 key 复用其节点与 ScopeId, 不重建子树.
                        ordered_cells.push(Rc::clone(existing_cell));
                    } else {
                        let item_scope = parent_scope.child();
                        let cell = Rc::new(RefCell::new(None));
                        map.insert(key, (item_scope, Rc::clone(&cell)));
                        ordered_cells.push(Rc::clone(&cell));
                        to_mount.push((item_scope, item, cell));
                    }
                }

                // 收集已移除的 key, 先销毁其 ScopeId 再排入子树移除.
                let removed_keys: Vec<K> =
                    map.keys().filter(|k| !seen.contains(*k)).cloned().collect();
                let mut to_remove = Vec::with_capacity(removed_keys.len());
                for key in removed_keys {
                    if let Some((old_scope, old_cell)) = map.remove(&key) {
                        old_scope.dispose();
                        to_remove.push(old_cell);
                    }
                }

                let builder_fn = Rc::clone(&builder);
                let patches_for_mount = Rc::clone(&patches);
                patches.borrow_mut().mutate_tree(move |tree| {
                    for cell in to_remove {
                        if let Some(node_id) = cell.borrow_mut().take() {
                            tree.remove_subtree(node_id);
                        }
                    }

                    for (item_scope, item, cell) in to_mount {
                        if !item_scope.is_alive() {
                            continue;
                        }
                        let view = builder_fn(item);
                        let mut sub_cx =
                            MountCx::new(tree, item_scope, Rc::clone(&patches_for_mount));
                        let node_id = view.mount(&mut sub_cx);
                        *cell.borrow_mut() = Some(node_id);
                    }

                    let ordered_ids: Vec<NodeId> = ordered_cells
                        .iter()
                        .filter_map(|cell| *cell.borrow())
                        .collect();
                    tree.set_children(host_id, ordered_ids);
                });
            }
        });

        host_id
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use opale_core::{DirtyFlags, PatchQueue, PhysicalSize, Viewport};
    use opale_reactive::ReactiveRuntime;

    use super::*;
    use crate::view::{drain_patches_until_quiescent, mount_root_view};

    fn vp() -> Viewport {
        Viewport::new(PhysicalSize::new(200, 100), 1.0)
    }

    #[test]
    fn reactive_background_updates_only_paint_facet_without_dirtying_layout() {
        let rt = ReactiveRuntime::new();
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let active = rt.enter(|| rt.root_scope().signal(false));

        let mut tree = mount_root_view(&rt, &patches, |_| {
            container(rect().size(40.0, 40.0)).background(move || {
                if active.get() {
                    Color::from_rgb8(255, 0, 0)
                } else {
                    Color::from_rgb8(0, 0, 255)
                }
            })
        });

        tree.layout(vp());
        assert!(
            !tree
                .dirty_flags(tree.root_id())
                .expect("root exists")
                .intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT)
        );

        rt.batch(|| active.set(true));
        let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);

        assert!(touched.contains(DirtyFlags::PAINT));
        assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));
    }

    #[test]
    fn show_mounts_unmounts_and_disposes_branch_scope_cleanly() {
        let rt = ReactiveRuntime::new();
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let visible = rt.enter(|| rt.root_scope().signal(true));
        let cleanups = Rc::new(Cell::new(0usize));

        let cleanups_ref = Rc::clone(&cleanups);
        let mut tree = mount_root_view(&rt, &patches, |_| {
            show(
                move || visible.get(),
                move || {
                    let c = Rc::clone(&cleanups_ref);
                    CleanupProbe { on_cleanup: c }
                },
            )
        });

        // RootHost + SlotWidget + CleanupProbe = 3 nodes.
        assert_eq!(tree.len(), 3);
        assert_eq!(cleanups.get(), 0);

        rt.batch(|| visible.set(false));
        drain_patches_until_quiescent(&rt, &mut tree, &patches);
        assert_eq!(tree.len(), 2);
        assert_eq!(cleanups.get(), 1);

        // 再次切回 true 重新挂载新分支.
        rt.batch(|| visible.set(true));
        drain_patches_until_quiescent(&rt, &mut tree, &patches);
        assert_eq!(tree.len(), 3);
        assert_eq!(cleanups.get(), 1);
    }

    struct CleanupProbe {
        on_cleanup: Rc<Cell<usize>>,
    }

    impl View for CleanupProbe {
        fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
            let c = self.on_cleanup;
            cx.scope().on_cleanup(move || c.set(c.get() + 1));
            rect().size(20.0, 20.0).mount(cx)
        }
    }

    #[test]
    fn for_each_reuses_surviving_nodes_and_disposes_removed_keys() {
        let rt = ReactiveRuntime::new();
        let patches = Rc::new(RefCell::new(PatchQueue::new()));
        let items = rt.enter(|| rt.root_scope().signal(vec![1u32, 2, 3]));
        let disposed = Rc::new(RefCell::new(Vec::<u32>::new()));

        let disposed_ref = Rc::clone(&disposed);
        let mut tree = mount_root_view(&rt, &patches, |_| {
            for_each(
                move || items.get(),
                |&id| id,
                move |id| KeyedProbe {
                    id,
                    disposed: Rc::clone(&disposed_ref),
                },
            )
            .horizontal()
            .gap(4.0)
        });

        let list_id = tree.children(tree.root_id()).expect("root")[0];
        let initial_children = tree.children(list_id).expect("list").to_vec();
        assert_eq!(initial_children.len(), 3);
        let node_1 = initial_children[0];
        let node_3 = initial_children[2];

        // 移除 key=2, 调换 3 与 1 的顺序, 并新增 key=4.
        rt.batch(|| items.set(vec![3, 1, 4]));
        drain_patches_until_quiescent(&rt, &mut tree, &patches);

        let updated_children = tree.children(list_id).expect("list").to_vec();
        assert_eq!(updated_children.len(), 3);
        // key=3 与 key=1 复用了原始 NodeId!
        assert_eq!(updated_children[0], node_3);
        assert_eq!(updated_children[1], node_1);
        assert_eq!(*disposed.borrow(), vec![2]);
    }

    struct KeyedProbe {
        id: u32,
        disposed: Rc<RefCell<Vec<u32>>>,
    }

    impl View for KeyedProbe {
        fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
            let log = self.disposed;
            let id = self.id;
            cx.scope().on_cleanup(move || log.borrow_mut().push(id));
            rect().size(16.0, 16.0).mount(cx)
        }
    }
}
