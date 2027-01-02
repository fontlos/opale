//! Interactive declarative [`Switch`] toggle view driven by [`SwitchTheme`](opale_theme::SwitchTheme),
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
use opale_scene::{Point, Rect, RoundedRect, Size};
use opale_theme::ControlSize;

use super::label::label;
use super::styled::paint_rounded_box;
use crate::mount::{AnyView, MountCx, View};
use crate::prop::{IntoProp, Prop};
use crate::theme::{ThemeStore, use_theme_store};

type ChangeCallback = Box<dyn FnMut(bool)>;

struct SwitchWidget {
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

impl SwitchWidget {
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

impl Widget for SwitchWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let sz = self
            .theme
            .with(|t| t.components.switch.size_style(self.control_size));
        let track_w = sz.track_width;
        let track_h = sz.track_height;

        if let Some(child) = cx.child_at(0) {
            let max_child_w = if bc.max().width.is_finite() {
                (bc.max().width - track_w - sz.gap).max(0.0)
            } else {
                f64::INFINITY
            };
            let child_bc = BoxConstraints::new(Size::ZERO, Size::new(max_child_w, bc.max().height));
            let child_size = cx.layout_child(child, child_bc);
            let total_h = track_h.max(child_size.height);
            let total = bc.constrain(Size::new(track_w + sz.gap + child_size.width, total_h));
            let child_y = ((total.height - child_size.height) * 0.5).max(0.0);
            cx.place_child(child, Point::new(track_w + sz.gap, child_y));
            total
        } else {
            bc.constrain(Size::new(track_w, track_h))
        }
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let is_disabled = cx.is_disabled();
        let is_focused = self.focused && !is_disabled;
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
                let bg = if self.pressed {
                    sw.on_track_active
                } else if self.hovered {
                    sw.on_track_hover
                } else {
                    sw.on_track
                };
                (bg, None, sw.thumb_on)
            } else {
                let bg = if self.hovered || self.pressed {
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

/// Declarative pill-style boolean toggle switch bound to a reactive [`Signal<bool>`].
pub struct Switch {
    checked: Signal<bool>,
    control_size: ControlSize,
    child: Option<AnyView>,
    aria_label: Option<String>,
    on_change: Option<ChangeCallback>,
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

fn switch_semantics(aria_label: &Option<String>, checked: bool) -> Semantics {
    let mut sem = Semantics::new(Role::Switch)
        .with_value(if checked { "true" } else { "false" })
        .with_focusable(true);
    if let Some(label) = aria_label {
        sem = sem.with_label(label.clone());
    }
    sem
}

impl View for Switch {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let theme = use_theme_store();
        let initial = self.checked.get_untracked();
        let synced = Rc::new(RefCell::new(initial));

        let child_id = self.child.map(|c| c.mount(cx));
        let node = cx.create_node(SwitchWidget {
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
            .set_semantics(node, switch_semantics(&aria_label, initial));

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
            queue.set_semantics(node, switch_semantics(&aria_label, next));
            if *synced.borrow() != next {
                *synced.borrow_mut() = next;
                queue.update_widget(node, DirtyFlags::PAINT, move |w| {
                    if let Some(sw) = w
                        .as_any_mut()
                        .and_then(|a| a.downcast_mut::<SwitchWidget>())
                    {
                        sw.set_external_checked(next);
                    }
                });
            }
        });

        node
    }
}
