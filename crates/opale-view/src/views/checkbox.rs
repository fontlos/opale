//! Interactive declarative [`Checkbox`] view driven by [`CheckboxTheme`](opale_theme::CheckboxTheme),
//! [`ControlSize`], [`ControlState`], keyboard `Space`/`Enter` toggling, and zero-effect theme resolution.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::event::{EventPhase, UiEvent};
use opale_core::layout::BoxConstraints;
use opale_core::tree::DirtyFlags;
use opale_core::widget::{EventCx, LayoutCx, PaintCx, Widget};
use opale_platform::command::CursorIcon;
use opale_platform::event::{ElementState, LogicalKey, NamedKey, PointerButton};
use opale_reactive::Signal;
use opale_scene::{BezPath, Cap, Join, Point, Rect, RoundedRect, Size, Stroke};
use opale_theme::ControlSize;

use super::label::label;
use super::styled::paint_rounded_box;
use crate::mount::{AnyView, MountCx, View};
use crate::prop::{IntoProp, Prop};
use crate::theme::{ThemeStore, use_theme_store};

type ChangeCallback = Box<dyn FnMut(bool)>;

struct CheckboxWidget {
    theme: ThemeStore,
    control_size: ControlSize,
    signal: Signal<bool>,
    synced: Rc<RefCell<bool>>,
    checked: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    space_pressed: bool,
    on_change: Option<ChangeCallback>,
}

impl CheckboxWidget {
    fn toggle(&mut self, cx: &mut EventCx<'_>) {
        let next = !self.checked;
        self.checked = next;
        *self.synced.borrow_mut() = next;
        self.signal.set(next);
        if let Some(cb) = self.on_change.as_mut() {
            cb(next);
        }
        cx.mark_dirty(DirtyFlags::PAINT);
    }

    fn set_external_checked(&mut self, checked: bool) {
        self.checked = checked;
    }
}

impl Widget for CheckboxWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let sz = self
            .theme
            .with(|t| t.components.checkbox.size_style(self.control_size));
        let box_size = sz.box_size;

        if let Some(child) = cx.child_at(0) {
            let max_child_w = if bc.max().width.is_finite() {
                (bc.max().width - box_size - sz.gap).max(0.0)
            } else {
                f64::INFINITY
            };
            let child_bc = BoxConstraints::new(Size::ZERO, Size::new(max_child_w, bc.max().height));
            let child_size = cx.layout_child(child, child_bc);
            let total_h = box_size.max(child_size.height);
            let total = bc.constrain(Size::new(box_size + sz.gap + child_size.width, total_h));
            let child_y = ((total.height - child_size.height) * 0.5).max(0.0);
            cx.place_child(child, Point::new(box_size + sz.gap, child_y));
            total
        } else {
            bc.constrain(Size::new(box_size, box_size))
        }
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let is_disabled = cx.is_disabled();
        let is_focused = self.focused && !is_disabled;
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
                let bg = if self.pressed {
                    cb.checked_active_bg
                } else if self.hovered {
                    cb.checked_hover_bg
                } else {
                    cb.checked_bg
                };
                (bg, None, cb.checkmark)
            } else {
                let bg = if self.hovered || self.pressed {
                    cb.unchecked_hover_bg
                } else {
                    cb.unchecked_bg
                };
                let border = if self.hovered || self.pressed {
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
        if cx.phase() != EventPhase::Target {
            return;
        }
        match event {
            UiEvent::PointerEnter { .. } => {
                if !self.hovered {
                    self.hovered = true;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::PointerLeave { .. } => {
                if self.hovered {
                    self.hovered = false;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::PointerDown {
                pointer,
                button: PointerButton::Left,
                ..
            } => {
                self.pressed = true;
                cx.capture_pointer(*pointer);
                cx.request_focus();
                cx.mark_dirty(DirtyFlags::PAINT);
                cx.stop_propagation();
            }
            UiEvent::PointerUp {
                button: PointerButton::Left,
                position,
                ..
            } if self.pressed => {
                self.pressed = false;
                if cx.bounds().contains(*position) {
                    self.toggle(cx);
                } else {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            UiEvent::WindowFocused(false) if self.pressed || self.space_pressed => {
                self.pressed = false;
                self.space_pressed = false;
                cx.mark_dirty(DirtyFlags::PAINT);
            }
            UiEvent::FocusIn => {
                if !self.focused {
                    self.focused = true;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::FocusOut => {
                let changed = self.focused || self.pressed || self.space_pressed;
                self.focused = false;
                self.pressed = false;
                self.space_pressed = false;
                if changed {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::KeyInput(key) => {
                if key.modifiers.control || key.modifiers.alt || key.modifiers.meta {
                    return;
                }
                match (&key.logical_key, key.state) {
                    (LogicalKey::Named(NamedKey::Enter), ElementState::Pressed) if !key.repeat => {
                        self.toggle(cx);
                        cx.stop_propagation();
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Pressed) if !key.repeat => {
                        self.space_pressed = true;
                        self.pressed = true;
                        cx.mark_dirty(DirtyFlags::PAINT);
                        cx.stop_propagation();
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Released)
                        if self.space_pressed =>
                    {
                        self.space_pressed = false;
                        self.pressed = false;
                        self.toggle(cx);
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

/// Declarative boolean checkbox bound to a reactive [`Signal<bool>`].
pub struct Checkbox {
    checked: Signal<bool>,
    control_size: ControlSize,
    child: Option<AnyView>,
    aria_label: Option<String>,
    on_change: Option<ChangeCallback>,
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

fn checkbox_semantics(aria_label: &Option<String>, checked: bool) -> Semantics {
    let mut sem = Semantics::new(Role::Checkbox)
        .with_value(if checked { "true" } else { "false" })
        .with_focusable(true);
    if let Some(label) = aria_label {
        sem = sem.with_label(label.clone());
    }
    sem
}

impl View for Checkbox {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let theme = use_theme_store();
        let initial = self.checked.get_untracked();
        let synced = Rc::new(RefCell::new(initial));

        let child_id = self.child.map(|c| c.mount(cx));
        let node = cx.create_node(CheckboxWidget {
            theme,
            control_size: self.control_size,
            signal: self.checked,
            synced: Rc::clone(&synced),
            checked: initial,
            hovered: false,
            pressed: false,
            focused: false,
            space_pressed: false,
            on_change: self.on_change,
        });
        if let Some(cid) = child_id {
            cx.tree_mut().set_children(node, vec![cid]);
        }

        let aria_label = self.aria_label;
        cx.tree_mut()
            .set_semantics(node, checkbox_semantics(&aria_label, initial));

        // 同步外部对 Signal<bool> 的变更并维护 Semantics::value; 自身切换跳过冗余 UpdateWidget 补丁.
        let signal = self.checked;
        let patches = cx.patches();
        let mut last_seen = initial;
        cx.scope().create_effect(move || {
            let next = signal.get();
            if next == last_seen {
                return;
            }
            last_seen = next;
            let mut queue = patches.borrow_mut();
            queue.set_semantics(node, checkbox_semantics(&aria_label, next));
            if *synced.borrow() != next {
                *synced.borrow_mut() = next;
                queue.update_widget(node, DirtyFlags::PAINT, move |w| {
                    if let Some(cb) = w
                        .as_any_mut()
                        .and_then(|a| a.downcast_mut::<CheckboxWidget>())
                    {
                        cb.set_external_checked(next);
                    }
                });
            }
        });

        node
    }
}
