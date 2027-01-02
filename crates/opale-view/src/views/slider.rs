//! Interactive declarative horizontal [`Slider`] view driven by
//! [`SliderTheme`](opale_theme::SliderTheme), supporting track click, pointer-captured
//! drag, optional discrete steps, keyboard stepping, and zero-effect theme resolution.

use std::any::Any;
use std::cell::RefCell;
use std::ops::RangeInclusive;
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

use super::common::{paint_rounded_box, resolve_axis, sanitize_non_negative};
use crate::mount::{MountCx, View};
use crate::theme::{ThemeStore, use_theme_store};

type ChangeCallback = Box<dyn FnMut(f64)>;

fn sanitize_range(range: RangeInclusive<f64>) -> (f64, f64) {
    let mut min = *range.start();
    let mut max = *range.end();
    if !min.is_finite() {
        min = 0.0;
    }
    if !max.is_finite() {
        max = min + 1.0;
    }
    if max < min {
        std::mem::swap(&mut min, &mut max);
    }
    (min, max)
}

fn clamp_and_quantize(raw: f64, min: f64, max: f64, step: Option<f64>) -> f64 {
    let base = if raw.is_finite() {
        raw.clamp(min, max)
    } else {
        min
    };
    if let Some(step) = step
        && step > 0.0
        && max > min
    {
        let snapped = min + ((base - min) / step).round() * step;
        snapped.clamp(min, max)
    } else {
        base
    }
}

fn format_slider_value(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    let rounded = value.round();
    if (value - rounded).abs() < 1e-6 {
        format!("{rounded:.0}")
    } else {
        let s = format!("{value:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

struct SliderWidget {
    theme: ThemeStore,
    control_size: ControlSize,
    width: Option<f64>,
    fill_width: bool,
    min: f64,
    max: f64,
    step: Option<f64>,
    signal: Signal<f64>,
    synced: Rc<RefCell<f64>>,
    value: f64,
    hovered: bool,
    dragging: bool,
    focused: bool,
    on_change: Option<ChangeCallback>,
}

impl SliderWidget {
    fn fraction(&self) -> f64 {
        let span = self.max - self.min;
        if span <= 0.0 {
            0.0
        } else {
            ((self.value - self.min) / span).clamp(0.0, 1.0)
        }
    }

    fn apply_value(&mut self, raw: f64, cx: &mut EventCx<'_>) {
        let next = clamp_and_quantize(raw, self.min, self.max, self.step);
        if (next - self.value).abs() <= 1e-9 {
            return;
        }
        self.value = next;
        *self.synced.borrow_mut() = next;
        let _ = self.signal.try_set(next);
        if let Some(cb) = self.on_change.as_mut() {
            cb(next);
        }
        cx.mark_dirty(DirtyFlags::PAINT);
    }

    fn set_from_pointer_x(&mut self, bounds: Rect, pointer_x: f64, cx: &mut EventCx<'_>) {
        let thumb_r = self
            .theme
            .with(|t| t.components.slider.size_style(self.control_size).thumb_size)
            * 0.5;
        let track_start = bounds.x0 + thumb_r;
        let track_end = (bounds.x1 - thumb_r).max(track_start);
        let travel = track_end - track_start;
        let frac = if travel <= 0.0 {
            0.0
        } else {
            ((pointer_x - track_start) / travel).clamp(0.0, 1.0)
        };
        let raw = self.min + frac * (self.max - self.min);
        self.apply_value(raw, cx);
    }

    fn set_external_value(&mut self, raw: f64) {
        self.value = clamp_and_quantize(raw, self.min, self.max, self.step);
    }
}

impl Widget for SliderWidget {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let (default_width, min_height) = self.theme.with(|t| {
            let s = &t.components.slider;
            (s.default_width, s.size_style(self.control_size).min_height)
        });
        let preferred_w = if self.fill_width && bc.max().width.is_finite() {
            bc.max().width
        } else {
            self.width.unwrap_or(default_width)
        };
        let (min_w, max_w) = resolve_axis(bc.min().width, bc.max().width, self.width, None, None);
        let w = preferred_w.clamp(min_w, max_w);
        bc.constrain(Size::new(w, min_height))
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let is_disabled = cx.is_disabled();
        let is_focused = self.focused && !is_disabled;
        let bounds = cx.bounds();

        let (sz, track_color, fill_color, thumb_bg, thumb_border, focus_ring) =
            self.theme.with(|t| {
                let s = &t.components.slider;
                let sz = s.size_style(self.control_size);

                let (track, fill, thumb, border) = if is_disabled {
                    (
                        s.disabled_track,
                        s.disabled_fill,
                        s.disabled_thumb,
                        Some((1.5, s.disabled_fill)),
                    )
                } else {
                    let fill = if self.dragging {
                        s.fill_active
                    } else if self.hovered {
                        s.fill_hover
                    } else {
                        s.fill
                    };
                    let thumb = if self.dragging {
                        s.thumb_active
                    } else if self.hovered {
                        s.thumb_hover
                    } else {
                        s.thumb
                    };
                    (s.track, fill, thumb, Some(s.thumb_border))
                };
                (sz, track, fill, thumb, border, s.focus_ring)
            });

        let thumb_r = sz.thumb_size * 0.5;
        let track_x0 = thumb_r.min(bounds.width() * 0.5);
        let track_x1 = (bounds.width() - thumb_r).max(track_x0);
        let track_y0 = (bounds.height() - sz.track_height) * 0.5;
        let track_rect = Rect::new(track_x0, track_y0, track_x1, track_y0 + sz.track_height);
        let track_radius = sz.track_height * 0.5;

        let scene = cx.scene();
        scene.fill_rounded_rect(
            RoundedRect::from_rect(track_rect, track_radius),
            track_color,
        );

        let frac = self.fraction();
        let thumb_cx = track_x0 + (track_x1 - track_x0) * frac;
        if thumb_cx > track_x0 {
            let fill_rect = Rect::new(track_x0, track_y0, thumb_cx, track_y0 + sz.track_height);
            scene.fill_rounded_rect(RoundedRect::from_rect(fill_rect, track_radius), fill_color);
        }

        let thumb_rect = Rect::from_origin_size(
            Point::new(thumb_cx - thumb_r, (bounds.height() - sz.thumb_size) * 0.5),
            Size::new(sz.thumb_size, sz.thumb_size),
        );
        paint_rounded_box(
            scene,
            thumb_rect,
            thumb_r,
            None,
            Some(thumb_bg),
            thumb_border,
        );

        if is_focused {
            let (fw, fc) = focus_ring;
            let outer = thumb_rect.inflate(2.0, 2.0);
            scene.stroke_rounded_rect(RoundedRect::from_rect(outer, thumb_r + 2.0), fw, fc);
        }
    }

    fn visual_overflow(&self) -> opale_core::layout::EdgeInsets {
        if !self.focused {
            return opale_core::layout::EdgeInsets::ZERO;
        }
        let fw = self.theme.with(|t| t.components.slider.focus_ring.0);
        opale_core::layout::EdgeInsets::all(2.0 + fw.max(0.0) * 0.5)
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        bounds.contains(point)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<CursorIcon> {
        Some(if self.dragging {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Pointer
        })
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
                position,
                ..
            } => {
                self.dragging = true;
                cx.capture_pointer(*pointer);
                cx.request_focus();
                self.set_from_pointer_x(cx.bounds(), position.x, cx);
                cx.mark_dirty(DirtyFlags::PAINT);
                cx.stop_propagation();
            }
            UiEvent::PointerMove { position, .. } if self.dragging => {
                self.set_from_pointer_x(cx.bounds(), position.x, cx);
                cx.stop_propagation();
            }
            UiEvent::PointerUp {
                button: PointerButton::Left,
                ..
            } if self.dragging => {
                self.dragging = false;
                cx.mark_dirty(DirtyFlags::PAINT);
                cx.stop_propagation();
            }
            UiEvent::WindowFocused(false) if self.dragging => {
                self.dragging = false;
                cx.mark_dirty(DirtyFlags::PAINT);
            }
            UiEvent::FocusIn => {
                if !self.focused {
                    self.focused = true;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::FocusOut => {
                let changed = self.focused || self.dragging;
                self.focused = false;
                self.dragging = false;
                if changed {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::KeyInput(key) if key.state == ElementState::Pressed => {
                if key.modifiers.control || key.modifiers.alt || key.modifiers.meta {
                    return;
                }
                let span = (self.max - self.min).max(0.0);
                let small_step = self.step.unwrap_or_else(|| (span / 100.0).max(1e-6));
                let large_step = (small_step * 10.0).min(span);

                let next = match &key.logical_key {
                    LogicalKey::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => {
                        Some(self.value + small_step)
                    }
                    LogicalKey::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => {
                        Some(self.value - small_step)
                    }
                    LogicalKey::Named(NamedKey::PageUp) => Some(self.value + large_step),
                    LogicalKey::Named(NamedKey::PageDown) => Some(self.value - large_step),
                    LogicalKey::Named(NamedKey::Home) => Some(self.min),
                    LogicalKey::Named(NamedKey::End) => Some(self.max),
                    _ => None,
                };
                if let Some(target) = next {
                    self.apply_value(target, cx);
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Declarative horizontal range slider bound to a reactive [`Signal<f64>`].
pub struct Slider {
    value: Signal<f64>,
    range: RangeInclusive<f64>,
    step: Option<f64>,
    control_size: ControlSize,
    width: Option<f64>,
    fill_width: bool,
    aria_label: Option<String>,
    on_change: Option<ChangeCallback>,
}

/// Create a horizontal [`Slider`] bound to `value` over `range` (`min..=max`).
pub fn slider(value: Signal<f64>, range: RangeInclusive<f64>) -> Slider {
    Slider {
        value,
        range,
        step: None,
        control_size: ControlSize::Md,
        width: None,
        fill_width: false,
        aria_label: None,
        on_change: None,
    }
}

impl Slider {
    /// Quantize slider values to discrete multiples of `step` from the range minimum.
    pub fn step(mut self, step: f64) -> Self {
        self.step = (step.is_finite() && step > 0.0).then_some(step);
        self
    }

    /// Set the semantic size scale (`Sm`, `Md`, or `Lg`).
    pub const fn control_size(mut self, size: ControlSize) -> Self {
        self.control_size = size;
        self
    }

    /// Use compact slider sizing (`ControlSize::Sm`).
    pub const fn sm(self) -> Self {
        self.control_size(ControlSize::Sm)
    }

    /// Use standard slider sizing (`ControlSize::Md`, the default).
    pub const fn md(self) -> Self {
        self.control_size(ControlSize::Md)
    }

    /// Use prominent slider sizing (`ControlSize::Lg`).
    pub const fn lg(self) -> Self {
        self.control_size(ControlSize::Lg)
    }

    /// Fix the slider's logical width.
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(sanitize_non_negative(width));
        self.fill_width = false;
        self
    }

    /// Stretch the slider to fill its parent's available width.
    pub const fn fill_width(mut self) -> Self {
        self.fill_width = true;
        self.width = None;
        self
    }

    /// Register a callback invoked whenever the user changes the slider value.
    pub fn on_change(mut self, cb: impl FnMut(f64) + 'static) -> Self {
        self.on_change = Some(Box::new(cb));
        self
    }

    /// Set an explicit accessible label for screen readers.
    pub fn aria_label(mut self, label: impl Into<String>) -> Self {
        self.aria_label = Some(label.into());
        self
    }
}

fn slider_semantics(aria_label: &Option<String>, value: f64) -> Semantics {
    let mut sem = Semantics::new(Role::Slider)
        .with_value(format_slider_value(value))
        .with_focusable(true);
    if let Some(label) = aria_label {
        sem = sem.with_label(label.clone());
    }
    sem
}

impl View for Slider {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let theme = use_theme_store();
        let (min, max) = sanitize_range(self.range);
        let initial = clamp_and_quantize(self.value.get_untracked(), min, max, self.step);
        let synced = Rc::new(RefCell::new(initial));

        let node = cx.create_node(SliderWidget {
            theme,
            control_size: self.control_size,
            width: self.width,
            fill_width: self.fill_width,
            min,
            max,
            step: self.step,
            signal: self.value,
            synced: Rc::clone(&synced),
            value: initial,
            hovered: false,
            dragging: false,
            focused: false,
            on_change: self.on_change,
        });

        let aria_label = self.aria_label;
        cx.tree_mut()
            .set_semantics(node, slider_semantics(&aria_label, initial));

        let signal = self.value;
        let step = self.step;
        let patches = cx.patches();
        let mut last_seen = initial;
        cx.scope().create_effect(move || {
            let next = clamp_and_quantize(signal.get(), min, max, step);
            if (next - last_seen).abs() <= 1e-9 {
                return;
            }
            last_seen = next;
            let mut queue = patches.borrow_mut();
            queue.set_semantics(node, slider_semantics(&aria_label, next));
            if (*synced.borrow() - next).abs() > 1e-9 {
                *synced.borrow_mut() = next;
                queue.update_widget(node, DirtyFlags::PAINT, move |w| {
                    if let Some(sl) = w
                        .as_any_mut()
                        .and_then(|a| a.downcast_mut::<SliderWidget>())
                    {
                        sl.set_external_value(next);
                    }
                });
            }
        });

        node
    }
}
