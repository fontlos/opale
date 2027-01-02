//! Declarative [`ScrollView`] viewport supporting wheel scrolling, nested scroll
//! bubbling, zero-relayout `DirtyFlags::TRANSFORM` child fragment reuse, and
//! theme-driven overlay scrollbars with drag and track-jump interaction.

use std::any::Any;

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::event::{EventPhase, UiEvent};
use opale_core::layout::BoxConstraints;
use opale_core::tree::DirtyFlags;
use opale_core::widget::{EventCx, LayoutCx, PaintCx, Widget};
use opale_platform::command::CursorIcon;
use opale_platform::event::{PointerButton, ScrollDelta};
use opale_scene::{ClipShape, Point, Rect, RoundedRect, Size, Vec2};
use opale_theme::ScrollbarTheme;

use super::styled::{BoxStyle, Styled};
use crate::mount::{AnyView, MountCx, View};
use crate::theme::{ThemeStore, use_theme_store};

/// Default logical pixels scrolled per discrete wheel line step.
const LINE_SCROLL_PX: f64 = 40.0;
/// Extra inward hit slop (logical pixels) so thin overlay scrollbars are easy to grab.
const SCROLLBAR_HIT_SLOP: f64 = 4.0;
/// Overflow threshold below which sub-pixel rounding noise does not trigger scrolling.
const OVERFLOW_EPSILON: f64 = 0.5;

type ScrollCallback = Box<dyn FnMut(Vec2)>;

/// Allowed scroll axes for [`ScrollView`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScrollAxis {
    /// Scroll vertically while constraining child width to the viewport width.
    #[default]
    Vertical,
    /// Scroll horizontally while constraining child height to the viewport height.
    Horizontal,
    /// Scroll freely along both vertical and horizontal axes.
    Both,
}

impl ScrollAxis {
    const fn allows_x(self) -> bool {
        matches!(self, Self::Horizontal | Self::Both)
    }

    const fn allows_y(self) -> bool {
        matches!(self, Self::Vertical | Self::Both)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarAxis {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug)]
struct DragState {
    axis: BarAxis,
    // 拖拽起点相对滑块顶/左边的偏移, 避免抓在滑块中间时发生跳变.
    grab_offset: f64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BarGeometry {
    pub(super) track: Rect,
    pub(super) thumb: Rect,
    pub(super) hit_rect: Rect,
}

pub(super) fn vertical_bar_geometry(
    bounds: Rect,
    content: Size,
    scroll: Vec2,
    max_scroll: Vec2,
    sb: ScrollbarTheme,
    has_horizontal: bool,
) -> Option<BarGeometry> {
    if max_scroll.y <= OVERFLOW_EPSILON || content.height <= 0.0 {
        return None;
    }
    let thickness = sb.thickness.max(2.0);
    let inset = sb.inset.max(0.0);
    let corner_gap = if has_horizontal {
        thickness + inset
    } else {
        0.0
    };

    let track_x1 = (bounds.x1 - inset).max(bounds.x0);
    let track_x0 = (track_x1 - thickness).max(bounds.x0);
    let track_y0 = bounds.y0 + inset;
    let track_y1 = (bounds.y1 - inset - corner_gap).max(track_y0);
    let track_len = track_y1 - track_y0;
    if track_len <= 1.0 || track_x1 <= track_x0 {
        return None;
    }

    let ratio = (bounds.height() / content.height).clamp(0.0, 1.0);
    let min_len = sb.min_thumb_length.max(8.0).min(track_len);
    let thumb_len = (track_len * ratio).clamp(min_len, track_len);
    let travel = (track_len - thumb_len).max(0.0);
    let frac = (scroll.y / max_scroll.y).clamp(0.0, 1.0);
    let thumb_y0 = track_y0 + travel * frac;

    let track = Rect::new(track_x0, track_y0, track_x1, track_y1);
    let thumb = Rect::new(track_x0, thumb_y0, track_x1, thumb_y0 + thumb_len);
    let hit_rect = Rect::new(
        (track_x0 - SCROLLBAR_HIT_SLOP).max(bounds.x0),
        track_y0,
        bounds.x1,
        track_y1,
    );
    Some(BarGeometry {
        track,
        thumb,
        hit_rect,
    })
}

fn horizontal_bar_geometry(
    bounds: Rect,
    content: Size,
    scroll: Vec2,
    max_scroll: Vec2,
    sb: ScrollbarTheme,
    has_vertical: bool,
) -> Option<BarGeometry> {
    if max_scroll.x <= OVERFLOW_EPSILON || content.width <= 0.0 {
        return None;
    }
    let thickness = sb.thickness.max(2.0);
    let inset = sb.inset.max(0.0);
    let corner_gap = if has_vertical { thickness + inset } else { 0.0 };

    let track_y1 = (bounds.y1 - inset).max(bounds.y0);
    let track_y0 = (track_y1 - thickness).max(bounds.y0);
    let track_x0 = bounds.x0 + inset;
    let track_x1 = (bounds.x1 - inset - corner_gap).max(track_x0);
    let track_len = track_x1 - track_x0;
    if track_len <= 1.0 || track_y1 <= track_y0 {
        return None;
    }

    let ratio = (bounds.width() / content.width).clamp(0.0, 1.0);
    let min_len = sb.min_thumb_length.max(8.0).min(track_len);
    let thumb_len = (track_len * ratio).clamp(min_len, track_len);
    let travel = (track_len - thumb_len).max(0.0);
    let frac = (scroll.x / max_scroll.x).clamp(0.0, 1.0);
    let thumb_x0 = track_x0 + travel * frac;

    let track = Rect::new(track_x0, track_y0, track_x1, track_y1);
    let thumb = Rect::new(thumb_x0, track_y0, thumb_x0 + thumb_len, track_y1);
    let hit_rect = Rect::new(
        track_x0,
        (track_y0 - SCROLLBAR_HIT_SLOP).max(bounds.y0),
        track_x1,
        bounds.y1,
    );
    Some(BarGeometry {
        track,
        thumb,
        hit_rect,
    })
}

/// Internal retained widget backing declarative [`ScrollView`].
pub(super) struct ScrollViewWidget {
    theme: ThemeStore,
    axis: ScrollAxis,
    show_scrollbars: bool,
    scroll_offset: Vec2,
    content_size: Size,
    viewport_size: Size,
    max_scroll: Vec2,
    hovered_bar: Option<BarAxis>,
    dragging: Option<DragState>,
    on_scroll: Option<ScrollCallback>,
}

impl ScrollViewWidget {
    fn new(
        theme: ThemeStore,
        axis: ScrollAxis,
        show_scrollbars: bool,
        on_scroll: Option<ScrollCallback>,
    ) -> Self {
        Self {
            theme,
            axis,
            show_scrollbars,
            scroll_offset: Vec2::ZERO,
            content_size: Size::ZERO,
            viewport_size: Size::ZERO,
            max_scroll: Vec2::ZERO,
            hovered_bar: None,
            dragging: None,
            on_scroll,
        }
    }

    fn scrollbar_theme(&self) -> ScrollbarTheme {
        self.theme.with(|t| t.components.scrollbar)
    }

    fn bar_geometries(&self, bounds: Rect) -> (Option<BarGeometry>, Option<BarGeometry>) {
        if !self.show_scrollbars {
            return (None, None);
        }
        let sb = self.scrollbar_theme();
        let has_v = self.axis.allows_y() && self.max_scroll.y > OVERFLOW_EPSILON;
        let has_h = self.axis.allows_x() && self.max_scroll.x > OVERFLOW_EPSILON;
        let v = has_v
            .then(|| {
                vertical_bar_geometry(
                    bounds,
                    self.content_size,
                    self.scroll_offset,
                    self.max_scroll,
                    sb,
                    has_h,
                )
            })
            .flatten();
        let h = has_h
            .then(|| {
                horizontal_bar_geometry(
                    bounds,
                    self.content_size,
                    self.scroll_offset,
                    self.max_scroll,
                    sb,
                    has_v,
                )
            })
            .flatten();
        (v, h)
    }

    fn set_scroll_offset(&mut self, next: Vec2) -> bool {
        let clamped = Vec2::new(
            if self.axis.allows_x() && next.x.is_finite() {
                next.x.clamp(0.0, self.max_scroll.x)
            } else {
                0.0
            },
            if self.axis.allows_y() && next.y.is_finite() {
                next.y.clamp(0.0, self.max_scroll.y)
            } else {
                0.0
            },
        );
        if (clamped.x - self.scroll_offset.x).abs() <= 1e-6
            && (clamped.y - self.scroll_offset.y).abs() <= 1e-6
        {
            return false;
        }
        self.scroll_offset = clamped;
        if let Some(cb) = self.on_scroll.as_mut() {
            cb(clamped);
        }
        true
    }

    fn update_scroll_from_thumb_start(
        &mut self,
        axis: BarAxis,
        bar: BarGeometry,
        thumb_start: f64,
    ) -> bool {
        match axis {
            BarAxis::Vertical => {
                let travel = (bar.track.height() - bar.thumb.height()).max(0.0);
                if travel <= 0.0 {
                    return false;
                }
                let frac = ((thumb_start - bar.track.y0) / travel).clamp(0.0, 1.0);
                self.set_scroll_offset(Vec2::new(self.scroll_offset.x, frac * self.max_scroll.y))
            }
            BarAxis::Horizontal => {
                let travel = (bar.track.width() - bar.thumb.width()).max(0.0);
                if travel <= 0.0 {
                    return false;
                }
                let frac = ((thumb_start - bar.track.x0) / travel).clamp(0.0, 1.0);
                self.set_scroll_offset(Vec2::new(frac * self.max_scroll.x, self.scroll_offset.y))
            }
        }
    }
}

impl Widget for ScrollViewWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = match self.axis {
            ScrollAxis::Vertical => BoxConstraints::new(
                Size::new(bc.min().width, 0.0),
                Size::new(bc.max().width, f64::INFINITY),
            ),
            ScrollAxis::Horizontal => BoxConstraints::new(
                Size::new(0.0, bc.min().height),
                Size::new(f64::INFINITY, bc.max().height),
            ),
            ScrollAxis::Both => BoxConstraints::unbounded(),
        };

        let content_size = if let Some(child) = cx.child_at(0) {
            let size = cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
            size
        } else {
            Size::ZERO
        };

        let viewport_size = bc.constrain(content_size);
        let max_x = if self.axis.allows_x() {
            (content_size.width - viewport_size.width).max(0.0)
        } else {
            0.0
        };
        let max_y = if self.axis.allows_y() {
            (content_size.height - viewport_size.height).max(0.0)
        } else {
            0.0
        };

        self.content_size = content_size;
        self.viewport_size = viewport_size;
        self.max_scroll = Vec2::new(max_x, max_y);

        // 内容收缩或视口变大时自动夹紧已有滚动偏移, 防止底部留白.
        let _ = self.set_scroll_offset(self.scroll_offset);
        viewport_size
    }

    fn clip_shape(&self, bounds: Rect) -> Option<ClipShape> {
        Some(ClipShape::Rect(bounds))
    }

    fn child_offset(&self) -> Vec2 {
        Vec2::new(-self.scroll_offset.x, -self.scroll_offset.y)
    }

    fn paint_overlay(&mut self, cx: &mut PaintCx<'_>) {
        if !self.show_scrollbars {
            return;
        }
        let bounds = cx.bounds();
        let (v_bar, h_bar) = self.bar_geometries(bounds);
        if v_bar.is_none() && h_bar.is_none() {
            return;
        }

        let sb = self.scrollbar_theme();
        let disabled = cx.is_disabled();
        let disabled_opacity = if disabled {
            self.theme.with(|t| t.metrics.disabled_opacity)
        } else {
            1.0
        };

        let scene = cx.scene();
        for (axis, bar_opt) in [(BarAxis::Vertical, v_bar), (BarAxis::Horizontal, h_bar)] {
            let Some(bar) = bar_opt else {
                continue;
            };
            let is_dragging = !disabled && self.dragging.is_some_and(|d| d.axis == axis);
            let is_hovered = !disabled && self.hovered_bar == Some(axis);

            let track_color = if is_dragging || is_hovered {
                sb.track_hover.multiply_alpha(disabled_opacity)
            } else {
                sb.track.multiply_alpha(disabled_opacity)
            };
            if track_color.to_rgba8().a > 0 {
                let track_rrect = RoundedRect::from_rect(bar.track, sb.radius);
                scene.fill_rounded_rect(track_rrect, track_color);
            }

            let thumb_color = if is_dragging {
                sb.thumb_active
            } else if is_hovered {
                sb.thumb_hover
            } else {
                sb.thumb
            }
            .multiply_alpha(disabled_opacity);
            if thumb_color.to_rgba8().a > 0 {
                let thumb_rrect = RoundedRect::from_rect(bar.thumb, sb.radius);
                scene.fill_rounded_rect(thumb_rrect, thumb_color);
            }
        }
    }

    fn cursor(&self) -> Option<CursorIcon> {
        if self.dragging.is_some() || self.hovered_bar.is_some() {
            Some(CursorIcon::Default)
        } else {
            None
        }
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        let local_bounds = Rect::from_origin_size(Point::ZERO, cx.bounds().size());

        match event {
            // 覆盖式滚动条在 Capture / Target 阶段优先拦截指针按下, 防止误触下方子控件.
            UiEvent::PointerDown {
                pointer,
                button: PointerButton::Left,
                position,
                ..
            } if matches!(cx.phase(), EventPhase::Capture | EventPhase::Target) => {
                let local = Point::new(position.x - cx.bounds().x0, position.y - cx.bounds().y0);
                let (v_bar, h_bar) = self.bar_geometries(local_bounds);

                let hit = v_bar
                    .filter(|b| b.hit_rect.contains(local))
                    .map(|b| (BarAxis::Vertical, b))
                    .or_else(|| {
                        h_bar
                            .filter(|b| b.hit_rect.contains(local))
                            .map(|b| (BarAxis::Horizontal, b))
                    });

                if let Some((axis, bar)) = hit {
                    let (coord, thumb_start, thumb_len) = match axis {
                        BarAxis::Vertical => (local.y, bar.thumb.y0, bar.thumb.height()),
                        BarAxis::Horizontal => (local.x, bar.thumb.x0, bar.thumb.width()),
                    };

                    let on_thumb = coord >= thumb_start && coord <= thumb_start + thumb_len;
                    if on_thumb {
                        self.dragging = Some(DragState {
                            axis,
                            grab_offset: coord - thumb_start,
                        });
                        cx.mark_dirty(DirtyFlags::PAINT);
                    } else {
                        // 点击轨道空白区时将滑块中心跳转至点击位置并直接进入拖拽态.
                        let target_start = coord - thumb_len * 0.5;
                        let moved = self.update_scroll_from_thumb_start(axis, bar, target_start);
                        self.dragging = Some(DragState {
                            axis,
                            grab_offset: thumb_len * 0.5,
                        });
                        cx.mark_dirty(if moved {
                            DirtyFlags::TRANSFORM
                        } else {
                            DirtyFlags::PAINT
                        });
                    }
                    self.hovered_bar = Some(axis);
                    cx.capture_pointer(*pointer);
                    cx.stop_propagation();
                }
            }
            UiEvent::PointerMove { position, .. }
                if matches!(cx.phase(), EventPhase::Capture | EventPhase::Target) =>
            {
                let local = Point::new(position.x - cx.bounds().x0, position.y - cx.bounds().y0);
                let (v_bar, h_bar) = self.bar_geometries(local_bounds);

                if let Some(drag) = self.dragging {
                    let bar = match drag.axis {
                        BarAxis::Vertical => v_bar,
                        BarAxis::Horizontal => h_bar,
                    };
                    if let Some(bar) = bar {
                        let coord = match drag.axis {
                            BarAxis::Vertical => local.y,
                            BarAxis::Horizontal => local.x,
                        };
                        if self.update_scroll_from_thumb_start(
                            drag.axis,
                            bar,
                            coord - drag.grab_offset,
                        ) {
                            cx.mark_dirty(DirtyFlags::TRANSFORM);
                        }
                    }
                    cx.stop_propagation();
                } else {
                    let next_hover = v_bar
                        .filter(|b| b.hit_rect.contains(local))
                        .map(|_| BarAxis::Vertical)
                        .or_else(|| {
                            h_bar
                                .filter(|b| b.hit_rect.contains(local))
                                .map(|_| BarAxis::Horizontal)
                        });
                    if self.hovered_bar != next_hover {
                        self.hovered_bar = next_hover;
                        cx.mark_dirty(DirtyFlags::PAINT);
                    }
                }
            }
            UiEvent::PointerUp { .. } | UiEvent::WindowFocused(false)
                if matches!(cx.phase(), EventPhase::Capture | EventPhase::Target) =>
            {
                if self.dragging.take().is_some() {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::PointerLeave { .. } if cx.phase() == EventPhase::Target => {
                if self.hovered_bar.take().is_some() {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            // 滚轮事件在 Target / Bubble 阶段消费: 嵌套 ScrollView 优先由内层滚动, 触底/触顶时冒泡给外层.
            UiEvent::Scroll {
                delta, modifiers, ..
            } if matches!(cx.phase(), EventPhase::Target | EventPhase::Bubble) => {
                let (raw_dx, raw_dy) = match *delta {
                    ScrollDelta::Lines { x, y } => (x * LINE_SCROLL_PX, y * LINE_SCROLL_PX),
                    ScrollDelta::Pixels { x, y } => (x, y),
                    _ => (0.0, 0.0),
                };
                let mut dx = if raw_dx.is_finite() { raw_dx } else { 0.0 };
                let mut dy = if raw_dy.is_finite() { raw_dy } else { 0.0 };

                // 水平滚动容器按住 Shift + 垂直滚轮时自动映射为水平滚动.
                if modifiers.shift && self.axis == ScrollAxis::Horizontal && dx == 0.0 && dy != 0.0
                {
                    dx = dy;
                    dy = 0.0;
                }

                let next = Vec2::new(self.scroll_offset.x - dx, self.scroll_offset.y - dy);
                if self.set_scroll_offset(next) {
                    cx.mark_dirty(DirtyFlags::TRANSFORM);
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

/// A declarative scrollable viewport wrapping a single child view.
///
/// Scrolling mutates only [`DirtyFlags::TRANSFORM`], skipping subtree layout
/// and reusing cached child [`SceneFragment`](opale_scene::SceneFragment)s.
pub struct ScrollView {
    child: AnyView,
    axis: ScrollAxis,
    show_scrollbars: bool,
    aria_label: Option<String>,
    on_scroll: Option<ScrollCallback>,
    style: BoxStyle,
}

/// Create a vertical [`ScrollView`] wrapping `child`.
pub fn scroll_view(child: impl View) -> ScrollView {
    ScrollView {
        child: child.into_any(),
        axis: ScrollAxis::Vertical,
        show_scrollbars: true,
        aria_label: None,
        on_scroll: None,
        style: BoxStyle::default(),
    }
}

impl ScrollView {
    /// Configure which axes are scrollable (defaults to [`ScrollAxis::Vertical`]).
    pub fn axis(mut self, axis: ScrollAxis) -> Self {
        self.axis = axis;
        self
    }

    /// Scroll vertically (the default).
    pub fn vertical(self) -> Self {
        self.axis(ScrollAxis::Vertical)
    }

    /// Scroll horizontally.
    pub fn horizontal(self) -> Self {
        self.axis(ScrollAxis::Horizontal)
    }

    /// Scroll freely along both vertical and horizontal axes.
    pub fn both(self) -> Self {
        self.axis(ScrollAxis::Both)
    }

    /// Show or hide overlay scrollbars (defaults to `true`).
    pub fn show_scrollbars(mut self, show: bool) -> Self {
        self.show_scrollbars = show;
        self
    }

    /// Attach an accessible name announced for this scroll container.
    pub fn aria_label(mut self, label: impl Into<String>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Register a callback invoked with the new logical scroll offset whenever it changes.
    pub fn on_scroll(mut self, cb: impl FnMut(Vec2) + 'static) -> Self {
        self.on_scroll = Some(Box::new(cb));
        self
    }
}

impl Styled for ScrollView {
    fn box_style_mut(&mut self) -> &mut BoxStyle {
        &mut self.style
    }
}

impl View for ScrollView {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let theme = use_theme_store();
        let child_id = self.child.mount(cx);
        let scroll_node = cx.create_node(ScrollViewWidget::new(
            theme,
            self.axis,
            self.show_scrollbars,
            self.on_scroll,
        ));
        cx.tree_mut().set_children(scroll_node, vec![child_id]);

        let mut sem = Semantics::new(Role::ScrollView);
        if let Some(label) = self.aria_label {
            sem = sem.with_label(label);
        }
        cx.tree_mut().set_semantics(scroll_node, sem);

        self.style.wrap_if_styled(cx, scroll_node)
    }
}
