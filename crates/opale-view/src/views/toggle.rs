//! Declarative boolean toggle views ([`Checkbox`] and [`Switch`]) and their
//! shared retained `ToggleWidget` driven by [`CheckboxTheme`](opale_theme::CheckboxTheme)
//! and [`SwitchTheme`](opale_theme::SwitchTheme).

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::event::UiEvent;
use opale_core::layout::BoxConstraints;
use opale_core::tree::DirtyFlags;
use opale_core::widget::{EventCx, LayoutCx, PaintCx, Widget};
use opale_platform::command::CursorIcon;
use opale_reactive::Signal;
use opale_scene::{BezPath, Cap, Join, Point, Rect, RoundedRect, Size, Stroke};
use opale_theme::ControlSize;

use super::common::{PressableState, paint_rounded_box};
use super::label::label;
use crate::mount::{AnyView, MountCx, View};
use crate::prop::{IntoProp, Prop};
use crate::theme::{ThemeStore, use_theme_store};

type ToggleCallback = Box<dyn FnMut(bool)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToggleKind {
    Checkbox,
    Switch,
}

impl ToggleKind {
    const fn role(self) -> Role {
        match self {
            Self::Checkbox => Role::Checkbox,
            Self::Switch => Role::Switch,
        }
    }
}

struct ToggleWidget {
    kind: ToggleKind,
    theme: ThemeStore,
    control_size: ControlSize,
    signal: Signal<bool>,
    synced: Rc<RefCell<bool>>,
    checked: bool,
    pressable: PressableState,
    on_change: Option<ToggleCallback>,
}

impl ToggleWidget {
    fn toggle(&mut self, cx: &mut EventCx<'_>) {
        let next = !self.checked;
        self.checked = next;
        *self.synced.borrow_mut() = next;
        let _ = self.signal.try_set(next);
        if let Some(cb) = self.on_change.as_mut() {
            cb(next);
        }
        cx.mark_dirty(DirtyFlags::PAINT);
    }

    fn set_external_checked(&mut self, checked: bool) {
        self.checked = checked;
    }

    fn paint_checkbox(&self, cx: &mut PaintCx<'_>) {
        let is_disabled = cx.is_disabled();
        let is_focused = self.pressable.focused && !is_disabled;
        let bounds = cx.bounds();

        let (sz, bg, border, check_color, focus_ring) = self.theme.with(|t| {
            let cb = &t.components.checkbox;
            let sz = cb.size_style(self.control_size);

            let (bg, border, check_color) = if is_disabled {
                let bg = if self.checked {
                    cb.disabled_checked_bg
                } else {
                    cb.disabled_bg
                };
                (bg, Some(cb.disabled_border), cb.disabled_checkmark)
            } else if self.checked {
                let bg = if self.pressable.pressed {
                    cb.checked_active_bg
                } else if self.pressable.hovered {
                    cb.checked_hover_bg
                } else {
                    cb.checked_bg
                };
                (bg, None, cb.checkmark)
            } else {
                let bg = if self.pressable.hovered || self.pressable.pressed {
                    cb.unchecked_hover_bg
                } else {
                    cb.unchecked_bg
                };
                let border = if self.pressable.hovered || self.pressable.pressed {
                    cb.unchecked_hover_border
                } else {
                    cb.unchecked_border
                };
                (bg, Some(border), cb.checkmark)
            };

            (sz, bg, border, check_color, cb.focus_ring)
        });

        let box_y = ((bounds.height() - sz.box_size) * 0.5).max(0.0);
        let box_rect =
            Rect::from_origin_size(Point::new(0.0, box_y), Size::new(sz.box_size, sz.box_size));

        let effective_border = if is_focused { Some(focus_ring) } else { border };
        paint_rounded_box(
            cx.scene(),
            box_rect,
            sz.radius,
            None,
            Some(bg),
            effective_border,
        );

        if self.checked {
            // 绘制居中矢量对勾路径, 随 box_size 等比缩放.
            let mut path = BezPath::new();
            let s = sz.box_size;
            path.move_to((box_rect.x0 + s * 0.24, box_rect.y0 + s * 0.52));
            path.line_to((box_rect.x0 + s * 0.43, box_rect.y0 + s * 0.71));
            path.line_to((box_rect.x0 + s * 0.76, box_rect.y0 + s * 0.31));
            let stroke = Stroke::new(sz.check_stroke)
                .with_caps(Cap::Round)
                .with_join(Join::Round);
            cx.scene().stroke_path(path, stroke, check_color);
        }

        // 若已勾选且获焦, 在勾选框外侧叠加一层高对比焦点环避免与主色融合.
        if is_focused && self.checked {
            let (fw, fc) = focus_ring;
            let outer = box_rect.inflate(1.5, 1.5);
            cx.scene()
                .stroke_rounded_rect(RoundedRect::from_rect(outer, sz.radius + 1.5), fw, fc);
        }
    }

    fn paint_switch(&self, cx: &mut PaintCx<'_>) {
        let is_disabled = cx.is_disabled();
        let is_focused = self.pressable.focused && !is_disabled;
        let bounds = cx.bounds();

        let (sz, track_bg, track_border, thumb_color, focus_ring) = self.theme.with(|t| {
            let sw = &t.components.switch;
            let sz = sw.size_style(self.control_size);

            let (track_bg, track_border, thumb_color) = if is_disabled {
                let bg = if self.checked {
                    sw.disabled_on_track
                } else {
                    sw.disabled_off_track
                };
                (bg, Some(sw.off_border), sw.disabled_thumb)
            } else if self.checked {
                let bg = if self.pressable.pressed {
                    sw.on_track_active
                } else if self.pressable.hovered {
                    sw.on_track_hover
                } else {
                    sw.on_track
                };
                (bg, None, sw.thumb_on)
            } else {
                let bg = if self.pressable.hovered || self.pressable.pressed {
                    sw.off_track_hover
                } else {
                    sw.off_track
                };
                (bg, Some(sw.off_border), sw.thumb)
            };

            (sz, track_bg, track_border, thumb_color, sw.focus_ring)
        });

        let track_y = ((bounds.height() - sz.track_height) * 0.5).max(0.0);
        let track_rect = Rect::from_origin_size(
            Point::new(0.0, track_y),
            Size::new(sz.track_width, sz.track_height),
        );
        let track_radius = sz.track_height * 0.5;

        paint_rounded_box(
            cx.scene(),
            track_rect,
            track_radius,
            None,
            Some(track_bg),
            track_border,
        );

        let pad = ((sz.track_height - sz.thumb_size) * 0.5).max(1.0);
        let thumb_x = if self.checked {
            (track_rect.x1 - pad - sz.thumb_size).max(track_rect.x0 + pad)
        } else {
            track_rect.x0 + pad
        };
        let thumb_y = track_rect.y0 + pad;
        let thumb_rect = Rect::from_origin_size(
            Point::new(thumb_x, thumb_y),
            Size::new(sz.thumb_size, sz.thumb_size),
        );
        cx.scene().fill_rounded_rect(
            RoundedRect::from_rect(thumb_rect, sz.thumb_size * 0.5),
            thumb_color,
        );

        if is_focused {
            let (fw, fc) = focus_ring;
            let outer = track_rect.inflate(1.5, 1.5);
            cx.scene().stroke_rounded_rect(
                RoundedRect::from_rect(outer, track_radius + 1.5),
                fw,
                fc,
            );
        }
    }
}

impl Widget for ToggleWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let (ind_w, ind_h, gap) = self.theme.with(|t| match self.kind {
            ToggleKind::Checkbox => {
                let sz = t.components.checkbox.size_style(self.control_size);
                (sz.box_size, sz.box_size, sz.gap)
            }
            ToggleKind::Switch => {
                let sz = t.components.switch.size_style(self.control_size);
                (sz.track_width, sz.track_height, sz.gap)
            }
        });

        if let Some(child) = cx.child_at(0) {
            let max_child_w = if bc.max().width.is_finite() {
                (bc.max().width - ind_w - gap).max(0.0)
            } else {
                f64::INFINITY
            };
            let child_bc = BoxConstraints::new(Size::ZERO, Size::new(max_child_w, bc.max().height));
            let child_size = cx.layout_child(child, child_bc);
            let total_h = ind_h.max(child_size.height);
            let total = bc.constrain(Size::new(ind_w + gap + child_size.width, total_h));
            let child_y = ((total.height - child_size.height) * 0.5).max(0.0);
            cx.place_child(child, Point::new(ind_w + gap, child_y));
            total
        } else {
            bc.constrain(Size::new(ind_w, ind_h))
        }
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        match self.kind {
            ToggleKind::Checkbox => self.paint_checkbox(cx),
            ToggleKind::Switch => self.paint_switch(cx),
        }
    }

    fn visual_overflow(&self) -> opale_core::layout::EdgeInsets {
        if !self.pressable.focused {
            return opale_core::layout::EdgeInsets::ZERO;
        }
        let fw = self.theme.with(|t| match self.kind {
            ToggleKind::Checkbox => t.components.checkbox.focus_ring.0,
            ToggleKind::Switch => t.components.switch.focus_ring.0,
        });
        let pad = 1.5 + fw.max(0.0) * 0.5;
        opale_core::layout::EdgeInsets::all(pad)
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        bounds.contains(point)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<CursorIcon> {
        Some(CursorIcon::Pointer)
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        if self.pressable.handle_event(cx, event) {
            self.toggle(cx);
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

fn toggle_semantics(kind: ToggleKind, aria_label: &Option<String>, checked: bool) -> Semantics {
    let mut sem = Semantics::new(kind.role())
        .with_value(if checked { "true" } else { "false" })
        .with_focusable(true);
    if let Some(label) = aria_label {
        sem = sem.with_label(label.clone());
    }
    sem
}

fn mount_toggle(
    kind: ToggleKind,
    checked: Signal<bool>,
    control_size: ControlSize,
    child: Option<AnyView>,
    aria_label: Option<String>,
    on_change: Option<ToggleCallback>,
    cx: &mut MountCx<'_>,
) -> NodeId {
    let theme = use_theme_store();
    let initial = checked.get_untracked();
    let synced = Rc::new(RefCell::new(initial));

    let child_id = child.map(|c| c.mount(cx));
    let node = cx.create_node(ToggleWidget {
        kind,
        theme,
        control_size,
        signal: checked,
        synced: Rc::clone(&synced),
        checked: initial,
        pressable: PressableState::default(),
        on_change,
    });
    if let Some(cid) = child_id {
        cx.tree_mut().set_children(node, vec![cid]);
    }

    cx.tree_mut()
        .set_semantics(node, toggle_semantics(kind, &aria_label, initial));

    // 同步外部对 Signal<bool> 的变更并维护 Semantics::value; 自身切换跳过冗余 UpdateWidget 补丁.
    let patches = cx.patches();
    let mut last_seen = initial;
    cx.scope().create_effect(move || {
        let next = checked.get();
        if next == last_seen {
            return;
        }
        last_seen = next;
        let mut queue = patches.borrow_mut();
        queue.set_semantics(node, toggle_semantics(kind, &aria_label, next));
        if *synced.borrow() != next {
            *synced.borrow_mut() = next;
            queue.update_widget(node, DirtyFlags::PAINT, move |w| {
                if let Some(toggle) = w
                    .as_any_mut()
                    .and_then(|a| a.downcast_mut::<ToggleWidget>())
                {
                    toggle.set_external_checked(next);
                }
            });
        }
    });

    node
}

/// Declarative boolean checkbox bound to a reactive [`Signal<bool>`].
pub struct Checkbox {
    checked: Signal<bool>,
    control_size: ControlSize,
    child: Option<AnyView>,
    aria_label: Option<String>,
    on_change: Option<ToggleCallback>,
}

/// Create a [`Checkbox`] bound to `checked`.
pub fn checkbox(checked: Signal<bool>) -> Checkbox {
    Checkbox {
        checked,
        control_size: ControlSize::Md,
        child: None,
        aria_label: None,
        on_change: None,
    }
}

impl Checkbox {
    /// Set the semantic size scale (`Sm`, `Md`, or `Lg`).
    pub const fn control_size(mut self, size: ControlSize) -> Self {
        self.control_size = size;
        self
    }

    /// Use compact checkbox sizing (`ControlSize::Sm`).
    pub const fn sm(self) -> Self {
        self.control_size(ControlSize::Sm)
    }

    /// Use standard checkbox sizing (`ControlSize::Md`, the default).
    pub const fn md(self) -> Self {
        self.control_size(ControlSize::Md)
    }

    /// Use prominent checkbox sizing (`ControlSize::Lg`).
    pub const fn lg(self) -> Self {
        self.control_size(ControlSize::Lg)
    }

    /// Attach a text label rendered beside the checkbox indicator.
    pub fn label(mut self, text: impl IntoProp<String>) -> Self {
        match text.into_prop() {
            Prop::Static(s) => {
                if self.aria_label.is_none() {
                    self.aria_label = Some(s.clone());
                }
                self.child = Some(label(s).into_any());
            }
            Prop::Reactive(getter) => {
                self.child = Some(label(getter).into_any());
            }
        }
        self
    }

    /// Attach a custom child view rendered beside the checkbox indicator.
    pub fn child(mut self, child: impl View) -> Self {
        self.child = Some(child.into_any());
        self
    }

    /// Register a callback invoked whenever the user toggles this checkbox.
    pub fn on_change(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.on_change = Some(Box::new(cb));
        self
    }

    /// Set an explicit accessible label for screen readers.
    pub fn aria_label(mut self, label: impl Into<String>) -> Self {
        self.aria_label = Some(label.into());
        self
    }
}

impl View for Checkbox {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        mount_toggle(
            ToggleKind::Checkbox,
            self.checked,
            self.control_size,
            self.child,
            self.aria_label,
            self.on_change,
            cx,
        )
    }
}

/// Declarative pill-style boolean toggle switch bound to a reactive [`Signal<bool>`].
pub struct Switch {
    checked: Signal<bool>,
    control_size: ControlSize,
    child: Option<AnyView>,
    aria_label: Option<String>,
    on_change: Option<ToggleCallback>,
}

/// Create a [`Switch`] bound to `checked`.
pub fn switch(checked: Signal<bool>) -> Switch {
    Switch {
        checked,
        control_size: ControlSize::Md,
        child: None,
        aria_label: None,
        on_change: None,
    }
}

impl Switch {
    /// Set the semantic size scale (`Sm`, `Md`, or `Lg`).
    pub const fn control_size(mut self, size: ControlSize) -> Self {
        self.control_size = size;
        self
    }

    /// Use compact switch sizing (`ControlSize::Sm`).
    pub const fn sm(self) -> Self {
        self.control_size(ControlSize::Sm)
    }

    /// Use standard switch sizing (`ControlSize::Md`, the default).
    pub const fn md(self) -> Self {
        self.control_size(ControlSize::Md)
    }

    /// Use prominent switch sizing (`ControlSize::Lg`).
    pub const fn lg(self) -> Self {
        self.control_size(ControlSize::Lg)
    }

    /// Attach a text label rendered beside the switch track.
    pub fn label(mut self, text: impl IntoProp<String>) -> Self {
        match text.into_prop() {
            Prop::Static(s) => {
                if self.aria_label.is_none() {
                    self.aria_label = Some(s.clone());
                }
                self.child = Some(label(s).into_any());
            }
            Prop::Reactive(getter) => {
                self.child = Some(label(getter).into_any());
            }
        }
        self
    }

    /// Attach a custom child view rendered beside the switch track.
    pub fn child(mut self, child: impl View) -> Self {
        self.child = Some(child.into_any());
        self
    }

    /// Register a callback invoked whenever the user toggles this switch.
    pub fn on_change(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.on_change = Some(Box::new(cb));
        self
    }

    /// Set an explicit accessible label for screen readers.
    pub fn aria_label(mut self, label: impl Into<String>) -> Self {
        self.aria_label = Some(label.into());
        self
    }
}

impl View for Switch {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        mount_toggle(
            ToggleKind::Switch,
            self.checked,
            self.control_size,
            self.child,
            self.aria_label,
            self.on_change,
            cx,
        )
    }
}
