//! Shared internal helpers for built-in views: pressable interaction state machine,
//! dimension/radii sanitizers, and rounded-box / scrollbar painting helpers.

use opale_core::event::{EventPhase, UiEvent};
use opale_core::layout::EdgeInsets;
use opale_core::tree::DirtyFlags;
use opale_core::widget::EventCx;
use opale_platform::event::{ElementState, LogicalKey, NamedKey, PointerButton};
use opale_scene::{BoxShadow, Brush, Color, Rect, RoundedRect, RoundedRectRadii, Scene};
use opale_theme::ScrollbarTheme;

/// Shared hover/press/focus/Enter/Space activation state machine for pressable
/// controls (`Button`, `Checkbox`, `Switch`).
#[derive(Default)]
pub(super) struct PressableState {
    pub(super) hovered: bool,
    pub(super) pressed: bool,
    pub(super) focused: bool,
    space_pressed: bool,
}

impl PressableState {
    /// Process a target-phase [`UiEvent`], updating visual interaction flags and
    /// returning `true` when the control was activated (click release inside bounds,
    /// non-repeat `Enter` press, or `Space` release following press).
    pub(super) fn handle_event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) -> bool {
        if cx.phase() != EventPhase::Target {
            return false;
        }
        match event {
            UiEvent::PointerEnter { .. } => {
                if !self.hovered {
                    self.hovered = true;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                false
            }
            UiEvent::PointerLeave { .. } => {
                if self.hovered {
                    self.hovered = false;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                false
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
                false
            }
            UiEvent::PointerUp {
                button: PointerButton::Left,
                position,
                ..
            } if self.pressed => {
                self.pressed = false;
                cx.mark_dirty(DirtyFlags::PAINT);
                cx.stop_propagation();
                cx.bounds().contains(*position)
            }
            UiEvent::WindowFocused(false) if self.pressed || self.space_pressed => {
                self.pressed = false;
                self.space_pressed = false;
                cx.mark_dirty(DirtyFlags::PAINT);
                false
            }
            UiEvent::FocusIn => {
                if !self.focused {
                    self.focused = true;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                false
            }
            UiEvent::FocusOut => {
                let changed = self.focused || self.pressed || self.space_pressed;
                self.focused = false;
                self.pressed = false;
                self.space_pressed = false;
                if changed {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                false
            }
            UiEvent::KeyInput(key) => {
                if key.modifiers.control || key.modifiers.alt || key.modifiers.meta {
                    return false;
                }
                match (&key.logical_key, key.state) {
                    (LogicalKey::Named(NamedKey::Enter), ElementState::Pressed) if !key.repeat => {
                        cx.stop_propagation();
                        true
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Pressed) if !key.repeat => {
                        self.space_pressed = true;
                        self.pressed = true;
                        cx.mark_dirty(DirtyFlags::PAINT);
                        cx.stop_propagation();
                        false
                    }
                    (LogicalKey::Named(NamedKey::Space), ElementState::Released)
                        if self.space_pressed =>
                    {
                        self.space_pressed = false;
                        self.pressed = false;
                        cx.mark_dirty(DirtyFlags::PAINT);
                        cx.stop_propagation();
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }
}

/// Paint a rounded rectangle box (optional drop shadow + solid fill + half-inset stroke).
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

/// Paint a box supporting independent corner radii and any [`Brush`] (including gradients).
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

/// Conservative outward visual overflow (in logical pixels) needed to fully contain `shadow`.
pub(super) fn box_shadow_overflow(shadow: BoxShadow) -> EdgeInsets {
    if shadow.inset {
        return EdgeInsets::ZERO;
    }
    let blur = if shadow.blur_radius.is_finite() {
        shadow.blur_radius.max(0.0)
    } else {
        0.0
    };
    let spread = if shadow.spread_radius.is_finite() {
        shadow.spread_radius
    } else {
        0.0
    };
    // 高斯模糊 3 sigma (= 1.5 * blur_radius) 加 1px 抗锯齿安全边距, 覆盖全部可见阴影羽化区.
    let pad = spread
        + if blur > 0.0 {
            (blur * 1.5).ceil() + 1.0
        } else {
            0.0
        };
    let ox = if shadow.offset.x.is_finite() {
        shadow.offset.x
    } else {
        0.0
    };
    let oy = if shadow.offset.y.is_finite() {
        shadow.offset.y
    } else {
        0.0
    };
    EdgeInsets::ltrb(
        (pad - ox).max(0.0),
        (pad - oy).max(0.0),
        (pad + ox).max(0.0),
        (pad + oy).max(0.0),
    )
}

/// Paint one overlay scrollbar (track + thumb) shared by `ScrollView` and `TextArea`.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_scrollbar(
    scene: &mut Scene,
    track: Rect,
    thumb: Rect,
    sb: ScrollbarTheme,
    is_hovered: bool,
    is_dragging: bool,
    is_disabled: bool,
    disabled_opacity: f32,
) {
    let alpha = if is_disabled { disabled_opacity } else { 1.0 };
    let active_drag = !is_disabled && is_dragging;
    let active_hover = !is_disabled && is_hovered;

    let track_color = if active_drag || active_hover {
        sb.track_hover
    } else {
        sb.track
    }
    .multiply_alpha(alpha);
    if track_color.to_rgba8().a > 0 {
        scene.fill_rounded_rect(RoundedRect::from_rect(track, sb.radius), track_color);
    }

    let thumb_color = if active_drag {
        sb.thumb_active
    } else if active_hover {
        sb.thumb_hover
    } else {
        sb.thumb
    }
    .multiply_alpha(alpha);
    if thumb_color.to_rgba8().a > 0 {
        scene.fill_rounded_rect(RoundedRect::from_rect(thumb, sb.radius), thumb_color);
    }
}

pub(super) fn sanitize_radii(radii: RoundedRectRadii) -> RoundedRectRadii {
    RoundedRectRadii::new(
        sanitize_non_negative(radii.top_left),
        sanitize_non_negative(radii.top_right),
        sanitize_non_negative(radii.bottom_right),
        sanitize_non_negative(radii.bottom_left),
    )
}

pub(super) fn is_sharp_radii(radii: RoundedRectRadii) -> bool {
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
