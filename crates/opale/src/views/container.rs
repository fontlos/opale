//! Declarative [`Container`] box view and its retained `ContainerWidget`.

use std::any::Any;

use opale_core::NodeId;
use opale_core::event::{EventPhase, UiEvent};
use opale_core::layout::{Alignment, BoxConstraints, EdgeInsets};
use opale_core::widget::{EventCx, LayoutCx, PaintCx, Widget};
use opale_platform::command::CursorIcon;
use opale_platform::event::{ElementState, LogicalKey, NamedKey, PointerButton};
use opale_scene::{BoxShadow, Color, Point, Rect, RoundedRect, Size};

use super::box_style::{BoxStyle, impl_box_style_methods};
use crate::mount::{AnyView, MountCx, View};

/// Internal retained widget backing declarative [`Container`] and styled layout containers.
pub(super) struct ContainerWidget {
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
    pub(super) pressed: bool,
}

impl Widget for ContainerWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let (min_w, max_w) = resolve_axis(
            bc.min().width,
            bc.max().width,
            self.width,
            self.min_width,
            self.max_width,
        );
        let (min_h, max_h) = resolve_axis(
            bc.min().height,
            bc.max().height,
            self.height,
            self.min_height,
            self.max_height,
        );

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
                self.width.filter(|v| v.is_finite()).unwrap_or(0.0),
                self.height.filter(|v| v.is_finite()).unwrap_or(0.0),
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
            UiEvent::WindowFocused(false) if self.pressed => {
                // 窗口失焦时重置按下态, 防止 Alt-Tab 切换后按钮停留在按压样式.
                self.pressed = false;
                if let Some(cb) = self.on_press.as_mut() {
                    cb(false);
                }
            }
            UiEvent::FocusIn => {
                if let Some(cb) = self.on_focus.as_mut() {
                    cb(true);
                }
            }
            UiEvent::FocusOut => {
                if self.pressed {
                    self.pressed = false;
                    if let Some(cb) = self.on_press.as_mut() {
                        cb(false);
                    }
                }
                if let Some(cb) = self.on_focus.as_mut() {
                    cb(false);
                }
            }
            UiEvent::KeyInput(key)
                if self.activate_on_key
                    && !key.modifiers.control
                    && !key.modifiers.alt
                    && !key.modifiers.meta =>
            {
                match (&key.logical_key, key.state) {
                    (LogicalKey::Named(NamedKey::Enter), ElementState::Pressed) if !key.repeat => {
                        if let Some(cb) = self.on_click.as_mut() {
                            cb();
                        }
                        cx.stop_propagation();
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Pressed) if !key.repeat => {
                        self.pressed = true;
                        if let Some(cb) = self.on_press.as_mut() {
                            cb(true);
                        }
                        cx.stop_propagation();
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Released)
                        if self.pressed =>
                    {
                        self.pressed = false;
                        if let Some(cb) = self.on_press.as_mut() {
                            cb(false);
                        }
                        if let Some(cb) = self.on_click.as_mut() {
                            cb();
                        }
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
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

    pub(super) fn dynamic_border(
        mut self,
        read: impl Fn() -> Option<(f64, Color)> + 'static,
    ) -> Self {
        self.style.set_dynamic_border(read);
        self
    }

    pub(super) fn on_focus(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.style.set_on_focus(cb);
        self
    }

    pub(super) fn activate_on_key(mut self, enabled: bool) -> Self {
        self.style.set_activate_on_key(enabled);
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
