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
use opale_platform::event::PointerButton;
use opale_reactive::untracked;
use opale_scene::{
    BoxShadow, Brush, Color, Point, Rect, RoundedRect, RoundedRectRadii, Scene, Size,
};
use opale_theme::{ColorSpec, LinearGradient, ShadowSpec};

use crate::mount::MountCx;
use crate::prop::{IntoColorProp, IntoProp, IntoShadowProp, Prop};
use crate::theme::{ThemeStore, use_theme_store};

type PropBinder = Box<dyn FnOnce(NodeId, &MountCx<'_>)>;

struct BoxVisual {
    background: Option<ColorSpec>,
    gradient: Option<LinearGradient>,
    rounded: RoundedRectRadii,
    border: Option<(f64, ColorSpec)>,
    shadow: Option<ShadowSpec>,
}

impl Default for BoxVisual {
    fn default() -> Self {
        Self {
            background: None,
            gradient: None,
            rounded: RoundedRectRadii::from_single_radius(0.0),
            border: None,
            shadow: None,
        }
    }
}

impl BoxVisual {
    fn uses_theme(&self) -> bool {
        self.background.is_some_and(ColorSpec::is_themed)
            || self
                .gradient
                .as_ref()
                .is_some_and(LinearGradient::is_themed)
            || self.border.is_some_and(|(_, c)| c.is_themed())
            || self.shadow.is_some_and(ShadowSpec::is_themed)
    }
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
}

/// Internal retained box widget backing [`Container`](super::Container) and styled layout containers.
pub(super) struct BoxWidget {
    visual: BoxVisual,
    layout: BoxLayout,
    interaction: Option<Box<BoxInteraction>>,
    theme: Option<ThemeStore>,
    pressed: bool,
}

impl BoxWidget {
    const fn new(
        visual: BoxVisual,
        layout: BoxLayout,
        interaction: Option<Box<BoxInteraction>>,
        theme: Option<ThemeStore>,
    ) -> Self {
        Self {
            visual,
            layout,
            interaction,
            theme,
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
        let (shadow, fill_brush, border) = if self.visual.uses_theme()
            && let Some(store) = &self.theme
        {
            store.with(|t| {
                let shadow = self.visual.shadow.and_then(|s| s.resolve(&t.shadows));
                let fill = if let Some(grad) = &self.visual.gradient {
                    Some(grad.resolve(bounds, Some(&t.colors)))
                } else {
                    self.visual
                        .background
                        .map(|c| Brush::Solid(c.resolve(&t.colors)))
                };
                let border = self.visual.border.map(|(w, c)| (w, c.resolve(&t.colors)));
                (shadow, fill, border)
            })
        } else {
            let shadow = self.visual.shadow.and_then(|s| match s {
                ShadowSpec::Fixed(bs) => Some(bs),
                ShadowSpec::Token(_) => None,
            });
            let fill = if let Some(grad) = &self.visual.gradient {
                Some(grad.resolve(bounds, None))
            } else {
                self.visual.background.and_then(|c| match c {
                    ColorSpec::Fixed(color) => Some(Brush::Solid(color)),
                    ColorSpec::Token(_) | ColorSpec::TokenAlpha(_, _) => None,
                })
            };
            let border = self.visual.border.and_then(|(w, c)| match c {
                ColorSpec::Fixed(color) => Some((w, color)),
                ColorSpec::Token(_) | ColorSpec::TokenAlpha(_, _) => None,
            });
            (shadow, fill, border)
        };

        paint_rounded_box_radii(
            cx.scene(),
            bounds,
            self.visual.rounded,
            shadow,
            fill_brush,
            border,
        );
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        let has_interaction = self.interaction.as_deref().is_some_and(|i| {
            i.on_click.is_some()
                || i.on_hover.is_some()
                || i.on_press.is_some()
                || i.cursor.is_some()
        });
        let interactive = has_interaction
            || self.visual.background.is_some()
            || self.visual.gradient.is_some()
            || self.visual.border.is_some();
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
        let width = sanitize_dim(width);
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

    /// Mount a [`BoxWidget`] with an optional single child node.
    pub(crate) fn mount_with_child(self, cx: &mut MountCx<'_>, child: Option<NodeId>) -> NodeId {
        let theme = self.needs_theme.then(use_theme_store);
        let node = cx.create_node(BoxWidget::new(
            self.visual,
            self.layout,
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
/// [`Stack`](super::Stack), [`ForEach`](super::ForEach)).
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

    /// Attach a static ([`BoxShadow`] / [`Elevation`](opale_theme::Elevation)) or reactive shadow.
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

// 绘制统一的圆角矩形盒子 (可选投影 + 填充 + 向内缩半线宽描边), 供 BoxWidget / ButtonWidget / TextInputWidget 复用.
pub(super) fn paint_rounded_box(
    scene: &mut Scene,
    bounds: Rect,
    rounded: f64,
    shadow: Option<BoxShadow>,
    background: Option<Color>,
    border: Option<(f64, Color)>,
) {
    paint_rounded_box_radii(
        scene,
        bounds,
        RoundedRectRadii::from_single_radius(rounded),
        shadow,
        background.map(Brush::Solid),
        border,
    );
}

// 支持四角独立圆角与任意 Brush (含渐变) 的盒子绘制.
pub(super) fn paint_rounded_box_radii(
    scene: &mut Scene,
    bounds: Rect,
    radii: RoundedRectRadii,
    shadow: Option<BoxShadow>,
    fill: Option<Brush>,
    border: Option<(f64, Color)>,
) {
    let rrect = RoundedRect::from_rect(bounds, radii);

    if let Some(shadow) = shadow {
        scene.box_shadow(rrect, shadow);
    }

    if let Some(brush) = fill {
        if !is_sharp_radii(radii) {
            scene.fill_rounded_rect(rrect, brush);
        } else {
            scene.fill_rect(bounds, brush);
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
        let stroke_radii = RoundedRectRadii::new(
            (radii.top_left - half).max(0.0),
            (radii.top_right - half).max(0.0),
            (radii.bottom_right - half).max(0.0),
            (radii.bottom_left - half).max(0.0),
        );
        let stroke_rrect = RoundedRect::from_rect(inset, stroke_radii);
        scene.stroke_rounded_rect(stroke_rrect, width, color);
    }
}

fn sanitize_radii(radii: RoundedRectRadii) -> RoundedRectRadii {
    RoundedRectRadii::new(
        sanitize_non_negative(radii.top_left),
        sanitize_non_negative(radii.top_right),
        sanitize_non_negative(radii.bottom_right),
        sanitize_non_negative(radii.bottom_left),
    )
}

fn is_sharp_radii(radii: RoundedRectRadii) -> bool {
    radii.top_left == 0.0
        && radii.top_right == 0.0
        && radii.bottom_right == 0.0
        && radii.bottom_left == 0.0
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
    if value.is_nan() || value < 0.0 {
        0.0
    } else {
        value
    }
}

pub(super) fn resolve_axis(
    parent_min: f64,
    parent_max: f64,
    fixed: Option<f64>,
    min: Option<f64>,
    max: Option<f64>,
) -> (f64, f64) {
    let mut lo = parent_min;
    let mut hi = parent_max;
    if let Some(req_min) = min {
        lo = lo.max(req_min).min(hi);
    }
    if let Some(req_max) = max {
        hi = hi.min(req_max).max(lo);
    }
    if let Some(req) = fixed {
        if req.is_infinite() {
            if hi.is_finite() {
                lo = hi;
            }
        } else {
            let clamped = req.clamp(lo, hi);
            lo = clamped;
            hi = clamped;
        }
    }
    (lo, hi)
}
