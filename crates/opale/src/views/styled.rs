//! Shared box-model foundation ([`BoxWidget`], [`BoxStyle`]), [`Styled`] & [`Interactive`]
//! traits, and rounded-box painting helpers.
//!
//! Built-in containers ([`Container`](super::Container), [`Flex`](super::Flex),
//! [`Stack`](super::Stack), [`ForEach`](super::ForEach)) embed [`BoxStyle`] and implement
//! [`Styled`] / [`Interactive`], gaining full box styling and interaction methods without
//! macro forwarding or extra `UiTree` nodes when unstyled.

use std::any::Any;

use opale_core::NodeId;
use opale_core::a11y::Semantics;
use opale_core::event::{EventPhase, UiEvent};
use opale_core::layout::{Alignment, BoxConstraints, EdgeInsets};
use opale_core::widget::{EventCx, LayoutCx, PaintCx, Widget};
use opale_platform::command::CursorIcon;
use opale_platform::event::{KeyEvent, PointerButton};
use opale_reactive::untracked;
use opale_scene::{BoxShadow, Color, Point, Rect, RoundedRect, Scene, Size};

use crate::mount::MountCx;
use crate::prop::{IntoProp, Prop};

type PropBinder = Box<dyn FnOnce(NodeId, &MountCx<'_>)>;
type KeyHandler = Box<dyn FnMut(&mut EventCx<'_>, &KeyEvent)>;

#[derive(Default)]
struct BoxVisual {
    background: Option<Color>,
    rounded: f64,
    border: Option<(f64, Color)>,
    shadow: Option<BoxShadow>,
}

#[derive(Default)]
struct BoxLayout {
    padding: EdgeInsets,
    width: Option<f64>,
    height: Option<f64>,
    min_width: Option<f64>,
    min_height: Option<f64>,
    max_width: Option<f64>,
    max_height: Option<f64>,
    alignment: Option<Alignment>,
}

// 交互回调与焦点配置单独装箱, 90% 的纯样式静态容器仅付 8 字节空指针 (None) 开销.
#[derive(Default)]
struct BoxInteraction {
    cursor: Option<CursorIcon>,
    focusable: bool,
    on_click: Option<Box<dyn FnMut()>>,
    on_hover: Option<Box<dyn FnMut(bool)>>,
    on_press: Option<Box<dyn FnMut(bool)>>,
    on_focus: Option<Box<dyn FnMut(bool)>>,
    on_key: Option<KeyHandler>,
}

/// Internal retained box widget backing [`Container`](super::Container) and styled layout containers.
pub(super) struct BoxWidget {
    visual: BoxVisual,
    layout: BoxLayout,
    interaction: Option<Box<BoxInteraction>>,
    pressed: bool,
}

impl BoxWidget {
    const fn new(
        visual: BoxVisual,
        layout: BoxLayout,
        interaction: Option<Box<BoxInteraction>>,
    ) -> Self {
        Self {
            visual,
            layout,
            interaction,
            pressed: false,
        }
    }
}

impl Widget for BoxWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let l = &self.layout;
        let (min_w, max_w) = resolve_axis(
            bc.min().width,
            bc.max().width,
            l.width,
            l.min_width,
            l.max_width,
        );
        let (min_h, max_h) = resolve_axis(
            bc.min().height,
            bc.max().height,
            l.height,
            l.min_height,
            l.max_height,
        );

        let own_bc = BoxConstraints::new(Size::new(min_w, min_h), Size::new(max_w, max_h));
        let inner_bc = own_bc.deflate(l.padding);
        let child_bc = if l.alignment.is_some() {
            inner_bc.loosen()
        } else {
            inner_bc
        };

        let child_count = cx.child_count();
        let mut content = Size::ZERO;
        for idx in 0..child_count {
            if let Some(child) = cx.child_at(idx) {
                let sz = cx.layout_child(child, child_bc);
                content.width = content.width.max(sz.width);
                content.height = content.height.max(sz.height);
            }
        }

        let natural = if child_count == 0 {
            own_bc.fill_or(Size::new(
                l.width.filter(|v| v.is_finite()).unwrap_or(0.0),
                l.height.filter(|v| v.is_finite()).unwrap_or(0.0),
            ))
        } else if l.alignment.is_some() {
            own_bc.fill_or(Size::new(
                content.width + l.padding.horizontal(),
                content.height + l.padding.vertical(),
            ))
        } else {
            own_bc.constrain(Size::new(
                content.width + l.padding.horizontal(),
                content.height + l.padding.vertical(),
            ))
        };

        let inner_area = Size::new(
            (natural.width - l.padding.horizontal()).max(0.0),
            (natural.height - l.padding.vertical()).max(0.0),
        );

        for idx in 0..child_count {
            if let Some(child) = cx.child_at(idx) {
                let child_size = cx.child_size(child);
                let offset = l
                    .alignment
                    .map_or(Point::ZERO, |align| align.position(inner_area, child_size));
                cx.place_child(
                    child,
                    Point::new(l.padding.left + offset.x, l.padding.top + offset.y),
                );
            }
        }

        natural
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        paint_rounded_box(
            cx.scene(),
            bounds,
            self.visual.rounded,
            self.visual.shadow,
            self.visual.background,
            self.visual.border,
        );
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        let has_interaction = self.interaction.as_deref().is_some_and(|i| {
            i.on_click.is_some()
                || i.on_hover.is_some()
                || i.on_press.is_some()
                || i.cursor.is_some()
        });
        let interactive =
            has_interaction || self.visual.background.is_some() || self.visual.border.is_some();
        interactive && bounds.contains(point)
    }

    fn focusable(&self) -> bool {
        self.interaction.as_deref().is_some_and(|i| i.focusable)
    }

    fn cursor(&self) -> Option<CursorIcon> {
        self.interaction.as_deref().and_then(|i| i.cursor)
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        if cx.phase() != EventPhase::Target {
            return;
        }
        let Some(inter) = self.interaction.as_deref_mut() else {
            return;
        };
        match event {
            UiEvent::PointerEnter { .. } => {
                if let Some(cb) = inter.on_hover.as_mut() {
                    cb(true);
                }
            }
            UiEvent::PointerLeave { .. } => {
                if let Some(cb) = inter.on_hover.as_mut() {
                    cb(false);
                }
            }
            UiEvent::PointerDown {
                pointer,
                button: PointerButton::Left,
                ..
            } => {
                if inter.on_click.is_some() || inter.on_press.is_some() {
                    self.pressed = true;
                    cx.capture_pointer(*pointer);
                    if inter.focusable {
                        cx.request_focus();
                    }
                    if let Some(cb) = inter.on_press.as_mut() {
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
                if let Some(cb) = inter.on_press.as_mut() {
                    cb(false);
                }
                if cx.bounds().contains(*position)
                    && let Some(cb) = inter.on_click.as_mut()
                {
                    cb();
                }
                cx.stop_propagation();
            }
            UiEvent::WindowFocused(false) if self.pressed => {
                // 窗口失焦时重置按下态, 防止 Alt-Tab 切换后按钮停留在按压样式.
                self.pressed = false;
                if let Some(cb) = inter.on_press.as_mut() {
                    cb(false);
                }
            }
            UiEvent::FocusIn => {
                if let Some(cb) = inter.on_focus.as_mut() {
                    cb(true);
                }
            }
            UiEvent::FocusOut => {
                if self.pressed {
                    self.pressed = false;
                    if let Some(cb) = inter.on_press.as_mut() {
                        cb(false);
                    }
                }
                if let Some(cb) = inter.on_focus.as_mut() {
                    cb(false);
                }
            }
            UiEvent::KeyInput(key) => {
                if let Some(cb) = inter.on_key.as_mut() {
                    cb(cx, key);
                }
            }
            _ => {}
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Opaque box-model builder state backing [`Styled`] and [`Interactive`] containers.
///
/// External crates cannot construct or inspect this type directly; built-in
/// containers expose its capabilities through [`Styled`] and [`Interactive`].
#[doc(hidden)]
#[derive(Default)]
pub struct BoxStyle {
    visual: BoxVisual,
    layout: BoxLayout,
    interaction: Option<Box<BoxInteraction>>,
    styled: bool,
    semantics: Option<Semantics>,
    binders: Vec<PropBinder>,
}

impl BoxStyle {
    fn interaction_mut(&mut self) -> &mut BoxInteraction {
        self.interaction
            .get_or_insert_with(|| Box::new(BoxInteraction::default()))
    }

    pub(crate) fn set_background(&mut self, color: impl IntoProp<Color>) {
        self.styled = true;
        match color.into_prop() {
            Prop::Static(c) => self.visual.background = Some(c),
            Prop::Reactive(getter) => {
                let initial = untracked(&getter);
                self.visual.background = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, Color>(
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

    pub(crate) fn set_rounded(&mut self, radius: impl IntoProp<f64>) {
        match radius.into_prop() {
            Prop::Static(r) => {
                let r = sanitize_non_negative(r);
                self.visual.rounded = r;
                self.styled |= r > 0.0;
            }
            Prop::Reactive(getter) => {
                self.styled = true;
                let initial = sanitize_non_negative(untracked(&getter));
                self.visual.rounded = initial;
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_non_negative(getter()),
                        |w, r| {
                            w.visual.rounded = r;
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_border(&mut self, width: f64, color: impl IntoProp<Color>) {
        self.styled = true;
        let width = sanitize_dim(width);
        match color.into_prop() {
            Prop::Static(c) => self.visual.border = Some((width, c)),
            Prop::Reactive(getter) => {
                let initial = untracked(&getter);
                self.visual.border = Some((width, initial));
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, Color>(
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

    pub(crate) fn set_dynamic_border(&mut self, read: impl Fn() -> Option<(f64, Color)> + 'static) {
        self.styled = true;
        let initial = untracked(&read).map(|(w, c)| (sanitize_dim(w), c));
        self.visual.border = initial;
        self.binders.push(Box::new(move |node, cx| {
            cx.bind_paint_with_initial::<BoxWidget, Option<(f64, Color)>>(
                node,
                initial,
                move || read().map(|(w, c)| (sanitize_dim(w), c)),
                |w, next| {
                    w.visual.border = next;
                },
            );
        }));
    }

    pub(crate) fn set_shadow(&mut self, shadow: impl IntoProp<BoxShadow>) {
        self.styled = true;
        match shadow.into_prop() {
            Prop::Static(s) => self.visual.shadow = Some(s),
            Prop::Reactive(getter) => {
                let initial = untracked(&getter);
                self.visual.shadow = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_paint_with_initial::<BoxWidget, BoxShadow>(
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
        self.layout.padding = insets;
        self.styled |= insets != EdgeInsets::ZERO;
    }

    pub(crate) fn set_width(&mut self, width: impl IntoProp<f64>) {
        self.styled = true;
        match width.into_prop() {
            Prop::Static(w) => self.layout.width = Some(sanitize_dim(w)),
            Prop::Reactive(getter) => {
                let initial = sanitize_dim(untracked(&getter));
                self.layout.width = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_dim(getter()),
                        |w, val| {
                            w.layout.width = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_height(&mut self, height: impl IntoProp<f64>) {
        self.styled = true;
        match height.into_prop() {
            Prop::Static(h) => self.layout.height = Some(sanitize_dim(h)),
            Prop::Reactive(getter) => {
                let initial = sanitize_dim(untracked(&getter));
                self.layout.height = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_dim(getter()),
                        |w, val| {
                            w.layout.height = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_min_width(&mut self, width: impl IntoProp<f64>) {
        self.styled = true;
        match width.into_prop() {
            Prop::Static(w) => self.layout.min_width = Some(sanitize_non_negative(w)),
            Prop::Reactive(getter) => {
                let initial = sanitize_non_negative(untracked(&getter));
                self.layout.min_width = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_non_negative(getter()),
                        |w, val| {
                            w.layout.min_width = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_min_height(&mut self, height: impl IntoProp<f64>) {
        self.styled = true;
        match height.into_prop() {
            Prop::Static(h) => self.layout.min_height = Some(sanitize_non_negative(h)),
            Prop::Reactive(getter) => {
                let initial = sanitize_non_negative(untracked(&getter));
                self.layout.min_height = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_non_negative(getter()),
                        |w, val| {
                            w.layout.min_height = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_max_width(&mut self, width: impl IntoProp<f64>) {
        self.styled = true;
        match width.into_prop() {
            Prop::Static(w) => self.layout.max_width = Some(sanitize_dim(w)),
            Prop::Reactive(getter) => {
                let initial = sanitize_dim(untracked(&getter));
                self.layout.max_width = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_dim(getter()),
                        |w, val| {
                            w.layout.max_width = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_max_height(&mut self, height: impl IntoProp<f64>) {
        self.styled = true;
        match height.into_prop() {
            Prop::Static(h) => self.layout.max_height = Some(sanitize_dim(h)),
            Prop::Reactive(getter) => {
                let initial = sanitize_dim(untracked(&getter));
                self.layout.max_height = Some(initial);
                self.binders.push(Box::new(move |node, cx| {
                    cx.bind_layout_with_initial::<BoxWidget, f64>(
                        node,
                        initial,
                        move || sanitize_dim(getter()),
                        |w, val| {
                            w.layout.max_height = Some(val);
                        },
                    );
                }));
            }
        }
    }

    pub(crate) fn set_alignment(&mut self, alignment: Alignment) {
        self.styled = true;
        self.layout.alignment = Some(alignment);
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

    pub(crate) fn set_on_key(&mut self, cb: impl FnMut(&mut EventCx<'_>, &KeyEvent) + 'static) {
        self.styled = true;
        self.interaction_mut().on_key = Some(Box::new(cb));
    }

    /// Mount a [`BoxWidget`] with an optional single child node.
    pub(crate) fn mount_with_child(self, cx: &mut MountCx<'_>, child: Option<NodeId>) -> NodeId {
        let node = cx.create_node(BoxWidget::new(self.visual, self.layout, self.interaction));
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
/// [`Stack`](super::Stack), [`ForEach`](super::ForEach)).
///
/// Methods preserve the concrete `Self` type so layout, styling, and `.child(...)` calls
/// chain in any order with zero wrapper nodes when unstyled.
pub trait Styled: Sized {
    /// Internal hook exposing this container's [`BoxStyle`].
    #[doc(hidden)]
    fn box_style_mut(&mut self) -> &mut BoxStyle;

    /// Set a static or reactive fill color (reactive updates only `PAINT`, skipping layout).
    fn background(mut self, color: impl IntoProp<Color>) -> Self {
        self.box_style_mut().set_background(color);
        self
    }

    /// Set a static or reactive corner radius in logical pixels (reactive updates only `PAINT`).
    fn rounded(mut self, radius: impl IntoProp<f64>) -> Self {
        self.box_style_mut().set_rounded(radius);
        self
    }

    /// Set a static or reactive border color with `width` (reactive updates only `PAINT`).
    fn border(mut self, width: f64, color: impl IntoProp<Color>) -> Self {
        self.box_style_mut().set_border(width, color);
        self
    }

    /// Attach a static or reactive [`BoxShadow`] rendered behind this container (reactive updates only `PAINT`).
    fn shadow(mut self, shadow: impl IntoProp<BoxShadow>) -> Self {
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

// 绘制统一的圆角矩形盒子 (可选投影 + 填充 + 向内缩半线宽描边), 供 BoxWidget 与 TextInput 复用.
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

/// Sanitize a finite non-negative logical dimension (non-finite or negative clamps to `0.0`).
pub(super) fn sanitize_non_negative(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Sanitize a dimension that may be `+INFINITY` (used by `.fill_width()` / `.fill_height()`).
pub(super) fn sanitize_dim(value: f64) -> f64 {
    if value.is_nan() { 0.0 } else { value.max(0.0) }
}

// 合并父级约束与自身 exact / min / max 覆写, 保持 lo <= hi 且永不向无界父轴输出无限 min.
fn resolve_axis(
    bc_min: f64,
    bc_max: f64,
    exact: Option<f64>,
    min_override: Option<f64>,
    max_override: Option<f64>,
) -> (f64, f64) {
    let mut lo = bc_min;
    let mut hi = bc_max;
    if let Some(min_v) = min_override {
        lo = lo.max(min_v);
    }
    if let Some(max_v) = max_override {
        hi = hi.min(max_v);
    }
    if let Some(exact_v) = exact {
        if exact_v.is_finite() {
            lo = exact_v;
            hi = exact_v;
        } else if hi.is_finite() {
            lo = hi;
        }
    }
    let clamped_hi = hi.clamp(bc_min, bc_max);
    let clamped_lo = lo.clamp(bc_min, clamped_hi);
    (clamped_lo, clamped_hi)
}
