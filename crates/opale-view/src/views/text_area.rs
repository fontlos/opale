//! Multi-line editable declarative [`TextArea`] view with soft wrapping,
//! vertical (and optional horizontal) scrolling, overlay scrollbar drag,
//! shared [`TextEditState`] selection/navigation, IME composition, and
//! zero-effect [`TextInputTheme`](opale_theme::TextInputTheme) resolution.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::event::{EventPhase, UiEvent};
use opale_core::layout::{BoxConstraints, EdgeInsets};
use opale_core::tree::DirtyFlags;
use opale_core::widget::{EventCx, LayoutCx, PaintCx, Widget};
use opale_platform::HostCommand;
use opale_platform::command::CursorIcon;
use opale_platform::event::{
    ElementState, ImeEvent, KeyEvent, LogicalKey, NamedKey, PointerButton, ScrollDelta,
};
use opale_reactive::Signal;
use opale_scene::{Point, Rect, RoundedRect, Size, Vec2};
use opale_text::{FontFamily, FontWeight, LineHeight, TextAlign, TextLayout, TextStyle};
use opale_theme::{ColorSpec, ControlSize, ScrollbarTheme, Theme};

use super::scroll_view::{BarGeometry, vertical_bar_geometry};
use super::styled::{paint_rounded_box, sanitize_non_negative};
use super::text_edit::TextEditState;
use crate::mount::{MountCx, SharedTextSystem, View};
use crate::theme::{ThemeStore, use_theme_store};

const SCROLL_MARGIN: f64 = 2.0;
const LINE_SCROLL_PX: f64 = 40.0;
const OVERFLOW_EPSILON: f64 = 0.5;
const DEFAULT_ROWS: usize = 4;

type TextCallback = Box<dyn FnMut(&str)>;

#[derive(Clone, Default)]
struct AreaOverrides {
    color: Option<ColorSpec>,
    placeholder_color: Option<ColorSpec>,
    caret_color: Option<ColorSpec>,
    background: Option<ColorSpec>,
    border: Option<(f64, ColorSpec)>,
    focus_border: Option<(f64, ColorSpec)>,
    rounded: Option<f64>,
    padding: Option<EdgeInsets>,
    width: Option<f64>,
    height: Option<f64>,
    font_size: Option<f32>,
    family: Option<FontFamily>,
    weight: Option<FontWeight>,
    line_height: Option<LineHeight>,
}

impl AreaOverrides {
    fn resolve_text_style(&self, theme: &Theme, size: ControlSize) -> TextStyle {
        let size_style = theme.components.text_input.size_style(size);
        let family = self
            .family
            .clone()
            .unwrap_or_else(|| theme.typography.font_family.clone());
        let font_size = self.font_size.unwrap_or(size_style.font_size);
        let weight = self.weight.unwrap_or(FontWeight::NORMAL);
        let line_height = self
            .line_height
            .unwrap_or(theme.typography.body.line_height);

        TextStyle::default()
            .with_align(TextAlign::Start)
            .with_family(family)
            .with_font_size(font_size)
            .with_weight(weight)
            .with_line_height(line_height)
    }
}

/// Internal retained widget backing declarative [`TextArea`].
pub(super) struct TextAreaWidget {
    text_system: SharedTextSystem,
    theme: ThemeStore,
    control_size: ControlSize,
    overrides: AreaOverrides,
    rows: usize,
    wrap: bool,
    value: Signal<String>,
    synced_text: Rc<RefCell<String>>,
    edit: TextEditState,
    placeholder: String,
    focused: bool,
    scroll: Vec2,
    style: TextStyle,
    cached_theme_layout_version: u64,
    on_change: Option<TextCallback>,
    display_layout: Option<TextLayout>,
    cached_wrap_width: Option<f32>,
    last_inner_size: Size,
    scrollbar_hovered: bool,
    scrollbar_drag_offset: Option<f64>,
}

impl TextAreaWidget {
    fn effective_padding(&self) -> EdgeInsets {
        self.overrides.padding.unwrap_or_else(|| {
            self.theme.with(|t| {
                t.components
                    .text_input
                    .size_style(self.control_size)
                    .padding
            })
        })
    }

    fn effective_caret_width(&self) -> f64 {
        self.theme.with(|t| t.components.text_input.caret_width)
    }

    fn scrollbar_theme(&self) -> ScrollbarTheme {
        self.theme.with(|t| t.components.scrollbar)
    }

    fn sync_themed_typography(&mut self) {
        let version = self.theme.layout_version();
        if self.cached_theme_layout_version == version {
            return;
        }
        self.cached_theme_layout_version = version;
        let next = self
            .theme
            .with(|t| self.overrides.resolve_text_style(t, self.control_size));
        if self.style != next {
            self.style = next;
            self.display_layout = None;
        }
    }

    fn is_showing_placeholder(&self) -> bool {
        self.edit.text().is_empty() && !self.edit.has_active_preedit()
    }

    fn fallback_line_height(&self) -> f64 {
        f64::from(
            self.style
                .line_height
                .resolve_fallback(self.style.sanitized_font_size()),
        )
    }

    fn desired_height(&self) -> f64 {
        if let Some(h) = self.overrides.height {
            return h;
        }
        let (padding, min_height) = self.theme.with(|t| {
            let sz = t.components.text_input.size_style(self.control_size);
            (self.overrides.padding.unwrap_or(sz.padding), sz.min_height)
        });
        let rows_h = (self.rows.max(1) as f64) * self.fallback_line_height();
        (rows_h + padding.vertical()).max(min_height)
    }

    fn sync_external_text(&mut self, next: String) {
        if self.edit.sync_external(next) {
            self.display_layout = None;
        }
    }

    fn wrap_width_for(&self, inner_width: f64) -> Option<f32> {
        if self.wrap && inner_width.is_finite() && inner_width > 0.0 {
            Some(inner_width as f32)
        } else {
            None
        }
    }

    fn ensure_layout(&mut self, inner_width: f64) {
        self.sync_themed_typography();
        let target_wrap = self.wrap_width_for(inner_width);
        if self.display_layout.is_some() && self.cached_wrap_width == target_wrap {
            return;
        }
        let layout = if self.is_showing_placeholder() {
            self.text_system
                .borrow_mut()
                .layout(&self.placeholder, &self.style, target_wrap)
        } else {
            let (composed, _, _) = self.edit.composed_display();
            self.text_system
                .borrow_mut()
                .layout(&composed, &self.style, target_wrap)
        };
        self.cached_wrap_width = target_wrap;
        self.display_layout = Some(layout);
    }

    fn caret_rect_in_text_space(&self) -> Rect {
        let caret_width = self.effective_caret_width();
        let Some(layout) = &self.display_layout else {
            return Rect::new(0.0, 0.0, caret_width, self.fallback_line_height());
        };
        if self.is_showing_placeholder() {
            return Rect::new(0.0, 0.0, caret_width, layout.fallback_line_height());
        }
        let (_, _, display_caret) = self.edit.composed_display();
        layout.caret_rect_at(display_caret, caret_width)
    }

    fn content_size(&self) -> Size {
        let Some(layout) = &self.display_layout else {
            return Size::ZERO;
        };
        if self.is_showing_placeholder() {
            return Size::ZERO;
        }
        let caret = self.caret_rect_in_text_space();
        Size::new(layout.width().max(caret.x1), layout.height().max(caret.y1))
    }

    fn max_scroll(&self, inner: Size) -> Vec2 {
        let content = self.content_size();
        let caret_w = self.effective_caret_width();
        let max_x = if self.wrap {
            0.0
        } else {
            (content.width + caret_w + SCROLL_MARGIN - inner.width).max(0.0)
        };
        let max_y = (content.height + SCROLL_MARGIN - inner.height).max(0.0);
        Vec2::new(max_x, max_y)
    }

    fn clamp_scroll(&mut self, inner: Size) {
        let max = self.max_scroll(inner);
        self.scroll.x = self.scroll.x.clamp(0.0, max.x);
        self.scroll.y = self.scroll.y.clamp(0.0, max.y);
    }

    fn ensure_caret_visible(&mut self, inner: Size) {
        if inner.width <= 0.0 || inner.height <= 0.0 {
            self.scroll = Vec2::ZERO;
            return;
        }
        let caret = self.caret_rect_in_text_space();
        if !self.wrap {
            if caret.x1 > self.scroll.x + inner.width {
                self.scroll.x = (caret.x1 - inner.width + SCROLL_MARGIN).max(0.0);
            } else if caret.x0 < self.scroll.x {
                self.scroll.x = (caret.x0 - SCROLL_MARGIN).max(0.0);
            }
        } else {
            self.scroll.x = 0.0;
        }

        if caret.y1 > self.scroll.y + inner.height {
            self.scroll.y = (caret.y1 - inner.height + SCROLL_MARGIN).max(0.0);
        } else if caret.y0 < self.scroll.y {
            self.scroll.y = (caret.y0 - SCROLL_MARGIN).max(0.0);
        }

        self.clamp_scroll(inner);
    }

    fn vertical_bar(&self, bounds: Rect, inner: Size) -> Option<BarGeometry> {
        let max = self.max_scroll(inner);
        if max.y <= OVERFLOW_EPSILON {
            return None;
        }
        let content = self.content_size();
        vertical_bar_geometry(
            bounds,
            Size::new(content.width, content.height + SCROLL_MARGIN),
            self.scroll,
            max,
            self.scrollbar_theme(),
            false,
        )
    }

    fn inner_size_from_bounds(&self, bounds: Rect) -> Size {
        let padding = self.effective_padding();
        Size::new(
            (bounds.width() - padding.horizontal()).max(0.0),
            (bounds.height() - padding.vertical()).max(0.0),
        )
    }

    fn pointer_to_text_point(&self, cx: &EventCx<'_>, position: Point) -> Point {
        let padding = self.effective_padding();
        let local = cx.to_local(position);
        Point::new(
            local.x - padding.left + self.scroll.x,
            local.y - padding.top + self.scroll.y,
        )
    }

    fn emit_ime_area(&mut self, cx: &mut EventCx<'_>, follow_caret: bool) {
        let bounds = cx.bounds();
        let inner = self.inner_size_from_bounds(bounds);
        self.last_inner_size = inner;
        self.ensure_layout(inner.width);
        if follow_caret {
            self.ensure_caret_visible(inner);
        } else {
            self.clamp_scroll(inner);
        }

        let padding = self.effective_padding();
        let caret = self.caret_rect_in_text_space();
        let origin_x = bounds.x0 + padding.left - self.scroll.x;
        let origin_y = bounds.y0 + padding.top - self.scroll.y;

        let min_x = bounds.x0 + padding.left;
        let max_x = (bounds.x1 - padding.right).max(min_x);
        let min_y = bounds.y0 + padding.top;
        let max_y = (bounds.y1 - padding.bottom).max(min_y);

        let x0 = (origin_x + caret.x0).clamp(min_x, max_x);
        let y0 = (origin_y + caret.y0).clamp(min_y, max_y);
        let area = Rect::new(
            x0,
            y0,
            x0 + caret.width().max(1.0),
            y0 + caret.height().max(1.0),
        );

        cx.push_command(HostCommand::SetImeArea {
            window: cx.window_id(),
            area,
        });
    }

    fn commit_text_change(&mut self, cx: &mut EventCx<'_>) {
        self.display_layout = None;
        let snapshot = self.edit.text().to_owned();
        *self.synced_text.borrow_mut() = snapshot.clone();
        let _ = self.value.try_set(snapshot);
        if let Some(cb) = self.on_change.as_mut() {
            cb(self.edit.text());
        }
        self.emit_ime_area(cx, true);
        // TextArea 高度由 rows 或显式 height 固定, 编辑文本仅改变内部滚动与绘制, 跳过整树重排.
        cx.mark_dirty(DirtyFlags::PAINT);
    }

    fn insert_text(&mut self, raw: &str, cx: &mut EventCx<'_>) -> bool {
        if !self.edit.replace_selection(raw) {
            return false;
        }
        self.commit_text_change(cx);
        true
    }

    fn handle_key(&mut self, key: &KeyEvent, cx: &mut EventCx<'_>) {
        if key.state != ElementState::Pressed {
            return;
        }
        if key.logical_key == LogicalKey::Named(NamedKey::Tab) {
            return;
        }

        let inner = self.inner_size_from_bounds(cx.bounds());
        self.ensure_layout(inner.width);

        let primary = key.modifiers.is_primary();
        let by_word = primary || key.modifiers.alt;
        let extend = key.modifiers.shift;

        // Ctrl/Cmd + A 全选.
        if primary
            && !key.modifiers.alt
            && let LogicalKey::Character(ch) = &key.logical_key
            && ch.eq_ignore_ascii_case("a")
        {
            if self.edit.select_all() {
                self.emit_ime_area(cx, true);
                cx.mark_dirty(DirtyFlags::PAINT);
            }
            cx.stop_propagation();
            return;
        }

        match &key.logical_key {
            LogicalKey::Named(NamedKey::Backspace) => {
                if self.edit.delete_backward(by_word) {
                    self.commit_text_change(cx);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::Delete) => {
                if self.edit.delete_forward(by_word) {
                    self.commit_text_change(cx);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::ArrowLeft) => {
                if self.edit.move_left(by_word, extend) {
                    self.emit_ime_area(cx, true);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::ArrowRight) => {
                if self.edit.move_right(by_word, extend) {
                    self.emit_ime_area(cx, true);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::ArrowUp) if !primary && !key.modifiers.alt => {
                if let Some(layout) = self.display_layout.as_ref()
                    && self.edit.move_vertical(layout, -1, extend)
                {
                    self.emit_ime_area(cx, true);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::ArrowDown) if !primary && !key.modifiers.alt => {
                if let Some(layout) = self.display_layout.as_ref()
                    && self.edit.move_vertical(layout, 1, extend)
                {
                    self.emit_ime_area(cx, true);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::PageUp) if !primary && !key.modifiers.alt => {
                let page_lines = (inner.height / self.fallback_line_height())
                    .floor()
                    .max(1.0) as isize;
                if let Some(layout) = self.display_layout.as_ref()
                    && self.edit.move_vertical(layout, -page_lines, extend)
                {
                    self.emit_ime_area(cx, true);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::PageDown) if !primary && !key.modifiers.alt => {
                let page_lines = (inner.height / self.fallback_line_height())
                    .floor()
                    .max(1.0) as isize;
                if let Some(layout) = self.display_layout.as_ref()
                    && self.edit.move_vertical(layout, page_lines, extend)
                {
                    self.emit_ime_area(cx, true);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::Home) => {
                let changed = if primary {
                    self.edit.move_doc_start(extend)
                } else {
                    self.edit
                        .move_line_start(self.display_layout.as_ref(), extend)
                };
                if changed {
                    self.emit_ime_area(cx, true);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::End) => {
                let changed = if primary {
                    self.edit.move_doc_end(extend)
                } else {
                    self.edit
                        .move_line_end(self.display_layout.as_ref(), extend)
                };
                if changed {
                    self.emit_ime_area(cx, true);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::Enter)
                if !key.modifiers.control && !key.modifiers.meta && !key.modifiers.alt =>
            {
                self.insert_text("\n", cx);
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::Space)
                if !key.modifiers.control && !key.modifiers.meta && !key.modifiers.alt =>
            {
                let text = key.text.as_deref().unwrap_or(" ");
                self.insert_text(text, cx);
                cx.stop_propagation();
            }
            LogicalKey::Character(ch)
                if !key.modifiers.control && !key.modifiers.meta && !key.modifiers.alt =>
            {
                let text = key.text.as_deref().unwrap_or(ch.as_str());
                if self.insert_text(text, cx) {
                    cx.stop_propagation();
                }
            }
            _ if !key.modifiers.control && !key.modifiers.meta && !key.modifiers.alt => {
                if let Some(text) = key.text.as_deref()
                    && self.insert_text(text, cx)
                {
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }

    fn handle_ime(&mut self, ime: &ImeEvent, cx: &mut EventCx<'_>) {
        match ime {
            ImeEvent::Enabled => {
                self.emit_ime_area(cx, true);
            }
            ImeEvent::Preedit { text, cursor } => {
                self.edit.set_preedit(text, *cursor);
                self.display_layout = None;
                self.emit_ime_area(cx, true);
                cx.mark_dirty(DirtyFlags::PAINT);
                cx.stop_propagation();
            }
            ImeEvent::Commit(text) => {
                let had_preedit = self.edit.clear_preedit();
                if !self.insert_text(text, cx) && had_preedit {
                    self.display_layout = None;
                    self.emit_ime_area(cx, true);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            ImeEvent::Disabled if self.edit.clear_preedit() => {
                self.display_layout = None;
                let inner = self.last_inner_size;
                self.ensure_layout(inner.width);
                self.clamp_scroll(inner);
                cx.mark_dirty(DirtyFlags::PAINT);
            }
            _ => {}
        }
    }

    fn set_scroll_y_from_thumb(&mut self, bar: BarGeometry, thumb_y0: f64, inner: Size) -> bool {
        let travel = (bar.track.height() - bar.thumb.height()).max(0.0);
        let max_y = self.max_scroll(inner).y;
        if travel <= 0.0 || max_y <= 0.0 {
            return false;
        }
        let frac = ((thumb_y0 - bar.track.y0) / travel).clamp(0.0, 1.0);
        let next_y = frac * max_y;
        if (next_y - self.scroll.y).abs() <= 1e-6 {
            return false;
        }
        self.scroll.y = next_y;
        true
    }
}

impl Widget for TextAreaWidget {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        self.sync_themed_typography();
        let padding = self.effective_padding();
        let desired_w = self
            .overrides
            .width
            .unwrap_or_else(|| self.theme.with(|t| t.components.text_input.default_width));
        let desired_h = self.desired_height();
        let size = bc.constrain(Size::new(desired_w, desired_h));

        let inner = Size::new(
            (size.width - padding.horizontal()).max(0.0),
            (size.height - padding.vertical()).max(0.0),
        );
        self.last_inner_size = inner;
        self.ensure_layout(inner.width);
        self.clamp_scroll(inner);
        size
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        let inner_size = self.inner_size_from_bounds(bounds);
        self.last_inner_size = inner_size;
        self.ensure_layout(inner_size.width);

        let is_disabled = cx.is_disabled();
        let show_focused = self.focused && !is_disabled;
        let padding = self.effective_padding();

        let (
            rounded,
            background,
            border,
            text_color,
            placeholder_color,
            caret_color,
            selection_color,
            sb,
            disabled_opacity,
        ) = self.theme.with(|t| {
            let ti = &t.components.text_input;
            let sz = ti.size_style(self.control_size);
            let rounded = self.overrides.rounded.unwrap_or(sz.radius);
            let background = if is_disabled {
                self.overrides
                    .background
                    .map_or(ti.background_disabled, |c| {
                        c.resolve(&t.colors).with_alpha(0.55)
                    })
            } else {
                self.overrides
                    .background
                    .map_or(ti.background, |c| c.resolve(&t.colors))
            };
            let border = if show_focused {
                self.overrides
                    .focus_border
                    .map_or(ti.focus_border, |(w, c)| (w, c.resolve(&t.colors)))
            } else if is_disabled {
                ti.border_disabled
            } else {
                self.overrides
                    .border
                    .map_or(ti.border, |(w, c)| (w, c.resolve(&t.colors)))
            };
            let text_color = if is_disabled {
                ti.text_disabled
            } else {
                self.overrides
                    .color
                    .map_or(ti.text, |c| c.resolve(&t.colors))
            };
            let placeholder_color = if is_disabled {
                ti.text_disabled
            } else {
                self.overrides
                    .placeholder_color
                    .map_or(ti.placeholder, |c| c.resolve(&t.colors))
            };
            let caret_color = self
                .overrides
                .caret_color
                .map_or(ti.caret, |c| c.resolve(&t.colors));
            (
                rounded,
                background,
                border,
                text_color,
                placeholder_color,
                caret_color,
                ti.selection,
                t.components.scrollbar,
                t.metrics.disabled_opacity,
            )
        });

        paint_rounded_box(
            cx.scene(),
            bounds,
            rounded,
            None,
            Some(background),
            Some(border),
        );

        let inner = Rect::new(
            bounds.x0 + padding.left,
            bounds.y0 + padding.top,
            (bounds.x1 - padding.right).max(bounds.x0 + padding.left),
            (bounds.y1 - padding.bottom).max(bounds.y0 + padding.top),
        );
        if inner.width() <= 0.0 || inner.height() <= 0.0 {
            return;
        }

        let text_origin = Point::new(inner.x0 - self.scroll.x, inner.y0 - self.scroll.y);
        let (_, preedit_range, _) = self.edit.composed_display();
        let caret_rect = self.caret_rect_in_text_space();

        cx.scene().push_clip_rect(inner);
        if let Some(layout) = &self.display_layout {
            if show_focused
                && !self.is_showing_placeholder()
                && !self.edit.has_active_preedit()
                && self.edit.has_selection()
            {
                for seg in layout.selection_rects(self.edit.anchor(), self.edit.focus()) {
                    let highlight = Rect::new(
                        text_origin.x + seg.x0,
                        text_origin.y + seg.y0,
                        text_origin.x + seg.x1,
                        text_origin.y + seg.y1,
                    );
                    cx.scene().fill_rect(highlight, selection_color);
                }
            }

            let brush_color = if self.is_showing_placeholder() {
                placeholder_color
            } else {
                text_color
            };
            layout.paint(cx.scene(), text_origin, brush_color);

            if let Some(range) = preedit_range {
                for seg in layout.range_rects(range) {
                    let underline = Rect::new(
                        text_origin.x + seg.x0,
                        text_origin.y + seg.y1 - 1.5,
                        text_origin.x + seg.x1,
                        text_origin.y + seg.y1,
                    );
                    cx.scene().fill_rect(underline, caret_color);
                }
            }
        }

        if show_focused {
            let draw_caret = Rect::new(
                text_origin.x + caret_rect.x0,
                text_origin.y + caret_rect.y0,
                text_origin.x + caret_rect.x1,
                text_origin.y + caret_rect.y1,
            );
            cx.scene().fill_rect(draw_caret, caret_color);
        }
        cx.scene().pop_layer();

        // 内容垂直溢出时在右侧绘制覆盖式细滚动条.
        if let Some(bar) = self.vertical_bar(bounds, inner_size) {
            let alpha = if is_disabled { disabled_opacity } else { 1.0 };
            let is_dragging = !is_disabled && self.scrollbar_drag_offset.is_some();
            let is_hovered = !is_disabled && self.scrollbar_hovered;

            let track_color = if is_dragging || is_hovered {
                sb.track_hover
            } else {
                sb.track
            }
            .multiply_alpha(alpha);
            if track_color.to_rgba8().a > 0 {
                cx.scene()
                    .fill_rounded_rect(RoundedRect::from_rect(bar.track, sb.radius), track_color);
            }

            let thumb_color = if is_dragging {
                sb.thumb_active
            } else if is_hovered {
                sb.thumb_hover
            } else {
                sb.thumb
            }
            .multiply_alpha(alpha);
            if thumb_color.to_rgba8().a > 0 {
                cx.scene()
                    .fill_rounded_rect(RoundedRect::from_rect(bar.thumb, sb.radius), thumb_color);
            }
        }
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        bounds.contains(point)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<CursorIcon> {
        Some(
            if self.scrollbar_drag_offset.is_some() || self.scrollbar_hovered {
                CursorIcon::Default
            } else {
                CursorIcon::Text
            },
        )
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        if cx.phase() != EventPhase::Target {
            return;
        }
        let local_bounds = Rect::from_origin_size(Point::ZERO, cx.bounds().size());
        let inner = self.inner_size_from_bounds(cx.bounds());

        match event {
            UiEvent::PointerDown {
                pointer,
                button: PointerButton::Left,
                position,
                modifiers,
                ..
            } => {
                self.ensure_layout(inner.width);
                let local = cx.to_local(*position);

                // 先检测右侧覆盖式滚动条点击/拖拽.
                if let Some(bar) = self.vertical_bar(local_bounds, inner)
                    && bar.hit_rect.contains(local)
                {
                    let on_thumb = local.y >= bar.thumb.y0 && local.y <= bar.thumb.y1;
                    if on_thumb {
                        self.scrollbar_drag_offset = Some(local.y - bar.thumb.y0);
                    } else {
                        let thumb_len = bar.thumb.height();
                        let _ = self.set_scroll_y_from_thumb(bar, local.y - thumb_len * 0.5, inner);
                        self.scrollbar_drag_offset = Some(thumb_len * 0.5);
                    }
                    self.scrollbar_hovered = true;
                    cx.capture_pointer(*pointer);
                    cx.mark_dirty(DirtyFlags::PAINT);
                    cx.stop_propagation();
                    return;
                }

                cx.request_focus();
                let had_preedit = self.edit.clear_preedit();
                if had_preedit {
                    self.display_layout = None;
                    self.ensure_layout(inner.width);
                }
                let text_pt = self.pointer_to_text_point(cx, *position);
                let _ =
                    self.edit
                        .pointer_down(self.display_layout.as_ref(), text_pt, modifiers.shift);
                if self.edit.is_pointer_selecting() {
                    cx.capture_pointer(*pointer);
                }
                self.emit_ime_area(cx, true);
                cx.mark_dirty(DirtyFlags::PAINT);
                cx.stop_propagation();
            }
            UiEvent::PointerMove { position, .. } => {
                self.ensure_layout(inner.width);
                if let Some(grab_offset) = self.scrollbar_drag_offset {
                    let local = cx.to_local(*position);
                    if let Some(bar) = self.vertical_bar(local_bounds, inner)
                        && self.set_scroll_y_from_thumb(bar, local.y - grab_offset, inner)
                    {
                        if self.focused {
                            self.emit_ime_area(cx, false);
                        }
                        cx.mark_dirty(DirtyFlags::PAINT);
                    }
                    cx.stop_propagation();
                    return;
                }

                if self.edit.is_pointer_selecting() {
                    let text_pt = self.pointer_to_text_point(cx, *position);
                    if self
                        .edit
                        .pointer_drag(self.display_layout.as_ref(), text_pt)
                    {
                        self.emit_ime_area(cx, true);
                        cx.mark_dirty(DirtyFlags::PAINT);
                    }
                    cx.stop_propagation();
                    return;
                }

                let local = cx.to_local(*position);
                let next_hover = self
                    .vertical_bar(local_bounds, inner)
                    .is_some_and(|b| b.hit_rect.contains(local));
                if self.scrollbar_hovered != next_hover {
                    self.scrollbar_hovered = next_hover;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::PointerUp {
                button: PointerButton::Left,
                ..
            } => {
                let mut changed = false;
                if self.scrollbar_drag_offset.take().is_some() {
                    changed = true;
                }
                if self.edit.is_pointer_selecting() {
                    self.edit.pointer_up();
                    changed = true;
                }
                if changed {
                    cx.mark_dirty(DirtyFlags::PAINT);
                    cx.stop_propagation();
                }
            }
            UiEvent::PointerLeave { .. } => {
                if self.scrollbar_hovered {
                    self.scrollbar_hovered = false;
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::Scroll { delta, .. } => {
                self.ensure_layout(inner.width);
                let (raw_dx, raw_dy) = match *delta {
                    ScrollDelta::Lines { x, y } => (x * LINE_SCROLL_PX, y * LINE_SCROLL_PX),
                    ScrollDelta::Pixels { x, y } => (x, y),
                    _ => (0.0, 0.0),
                };
                let dx = if raw_dx.is_finite() { raw_dx } else { 0.0 };
                let dy = if raw_dy.is_finite() { raw_dy } else { 0.0 };

                let max = self.max_scroll(inner);
                let next_x = if self.wrap {
                    0.0
                } else {
                    (self.scroll.x - dx).clamp(0.0, max.x)
                };
                let next_y = (self.scroll.y - dy).clamp(0.0, max.y);
                if (next_x - self.scroll.x).abs() > 1e-6 || (next_y - self.scroll.y).abs() > 1e-6 {
                    self.scroll = Vec2::new(next_x, next_y);
                    if self.focused {
                        self.emit_ime_area(cx, false);
                    }
                    cx.mark_dirty(DirtyFlags::PAINT);
                    cx.stop_propagation();
                }
            }
            UiEvent::FocusIn => {
                self.focused = true;
                cx.push_command(HostCommand::SetImeAllowed {
                    window: cx.window_id(),
                    allowed: true,
                });
                self.emit_ime_area(cx, true);
                cx.mark_dirty(DirtyFlags::PAINT);
            }
            UiEvent::FocusOut => {
                self.focused = false;
                self.edit.pointer_up();
                self.scrollbar_drag_offset = None;
                let had_preedit = self.edit.clear_preedit();
                cx.push_command(HostCommand::SetImeAllowed {
                    window: cx.window_id(),
                    allowed: false,
                });
                if had_preedit {
                    self.display_layout = None;
                    self.ensure_layout(inner.width);
                    self.clamp_scroll(inner);
                }
                cx.mark_dirty(DirtyFlags::PAINT);
            }
            UiEvent::WindowFocused(false) => {
                self.edit.pointer_up();
                self.scrollbar_drag_offset = None;
                if self.edit.clear_preedit() {
                    self.display_layout = None;
                    self.ensure_layout(inner.width);
                    self.clamp_scroll(inner);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::KeyInput(key) => self.handle_key(key, cx),
            UiEvent::Ime(ime) => self.handle_ime(ime, cx),
            _ => {}
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Declarative multi-line editable text area bound two-way to a writable [`Signal<String>`].
///
/// Supports soft wrapping (or optional `.no_wrap()`), vertical scrolling with an overlay
/// scrollbar, `Enter` newlines, multi-line selection, vertical `preferred_x` navigation,
/// `PageUp`/`PageDown`, `Home`/`End` (line and document), and full IME composition.
pub struct TextArea {
    value: Signal<String>,
    placeholder: String,
    rows: usize,
    wrap: bool,
    control_size: ControlSize,
    overrides: AreaOverrides,
    aria_label: Option<String>,
    on_change: Option<TextCallback>,
}

/// Create a multi-line [`TextArea`] bound two-way to `value`.
pub fn text_area(value: Signal<String>) -> TextArea {
    TextArea {
        value,
        placeholder: String::new(),
        rows: DEFAULT_ROWS,
        wrap: true,
        control_size: ControlSize::Md,
        overrides: AreaOverrides::default(),
        aria_label: None,
        on_change: None,
    }
}

impl TextArea {
    /// Set placeholder text shown when the text area is empty and has no active IME preedit.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Set the default visible line count used when no explicit `.height(...)` is set (default `4`).
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows.max(1);
        self
    }

    /// Enable or disable soft line wrapping (defaults to `true`).
    pub const fn wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Disable soft line wrapping and scroll horizontally for long lines.
    pub const fn no_wrap(self) -> Self {
        self.wrap(false)
    }

    /// Select a semantic [`ControlSize`] resolved from `theme.components.text_input`.
    pub const fn control_size(mut self, size: ControlSize) -> Self {
        self.control_size = size;
        self
    }

    /// Use compact text area sizing (`ControlSize::Sm`).
    pub const fn sm(self) -> Self {
        self.control_size(ControlSize::Sm)
    }

    /// Use standard text area sizing (`ControlSize::Md`, the default).
    pub const fn md(self) -> Self {
        self.control_size(ControlSize::Md)
    }

    /// Use prominent text area sizing (`ControlSize::Lg`).
    pub const fn lg(self) -> Self {
        self.control_size(ControlSize::Lg)
    }

    /// Override the font size in logical pixels.
    pub fn font_size(mut self, size: f32) -> Self {
        self.overrides.font_size = Some(if size.is_finite() {
            size.max(1.0)
        } else {
            14.0
        });
        self
    }

    /// Override the primary font family.
    pub fn family(mut self, family: FontFamily) -> Self {
        self.overrides.family = Some(family);
        self
    }

    /// Override the font weight.
    pub const fn weight(mut self, weight: FontWeight) -> Self {
        self.overrides.weight = Some(weight);
        self
    }

    /// Override line height specification.
    pub const fn line_height(mut self, line_height: LineHeight) -> Self {
        self.overrides.line_height = Some(line_height);
        self
    }

    /// Override the text foreground color.
    pub fn color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.overrides.color = Some(color.into());
        self
    }

    /// Override the placeholder text color.
    pub fn placeholder_color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.overrides.placeholder_color = Some(color.into());
        self
    }

    /// Override the caret and IME preedit underline color.
    pub fn caret_color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.overrides.caret_color = Some(color.into());
        self
    }

    /// Override the box background fill color.
    pub fn background(mut self, color: impl Into<ColorSpec>) -> Self {
        self.overrides.background = Some(color.into());
        self
    }

    /// Override the unfocused border width and color.
    pub fn border(mut self, width: f64, color: impl Into<ColorSpec>) -> Self {
        self.overrides.border = Some((sanitize_non_negative(width), color.into()));
        self
    }

    /// Override the focused border width and color.
    pub fn focus_border(mut self, width: f64, color: impl Into<ColorSpec>) -> Self {
        self.overrides.focus_border = Some((sanitize_non_negative(width), color.into()));
        self
    }

    /// Override corner radius in logical pixels.
    pub fn rounded(mut self, radius: f64) -> Self {
        self.overrides.rounded = Some(sanitize_non_negative(radius));
        self
    }

    /// Override inner padding around the text area.
    pub fn padding(mut self, insets: impl Into<EdgeInsets>) -> Self {
        self.overrides.padding = Some(insets.into());
        self
    }

    /// Set a fixed logical width.
    pub fn width(mut self, width: f64) -> Self {
        self.overrides.width = Some(sanitize_non_negative(width));
        self
    }

    /// Set a fixed logical height.
    pub fn height(mut self, height: f64) -> Self {
        self.overrides.height = Some(sanitize_non_negative(height));
        self
    }

    /// Set fixed width and height in logical pixels.
    pub fn size(self, width: f64, height: f64) -> Self {
        self.width(width).height(height)
    }

    /// Attach an accessible label for assistive technologies.
    pub fn aria_label(mut self, label: impl Into<String>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Register a callback invoked after every user edit or IME commit.
    pub fn on_change(mut self, cb: impl FnMut(&str) + 'static) -> Self {
        self.on_change = Some(Box::new(cb));
        self
    }
}

impl View for TextArea {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let theme = use_theme_store();
        let initial_text = self.value.get_untracked();
        let synced_text = Rc::new(RefCell::new(initial_text.clone()));
        let style = theme.with(|t| self.overrides.resolve_text_style(t, self.control_size));
        let cached_theme_layout_version = theme.layout_version();

        let widget = TextAreaWidget {
            text_system: cx.text_system(),
            theme,
            control_size: self.control_size,
            overrides: self.overrides,
            rows: self.rows,
            wrap: self.wrap,
            value: self.value,
            synced_text: Rc::clone(&synced_text),
            edit: TextEditState::multi_line(initial_text.clone()),
            placeholder: self.placeholder,
            focused: false,
            scroll: Vec2::ZERO,
            style,
            cached_theme_layout_version,
            on_change: self.on_change,
            display_layout: None,
            cached_wrap_width: None,
            last_inner_size: Size::ZERO,
            scrollbar_hovered: false,
            scrollbar_drag_offset: None,
        };
        let node = cx.create_node(widget);

        let mut initial_semantics = Semantics::new(Role::TextInput)
            .with_value(initial_text.clone())
            .with_focusable(true);
        if let Some(label) = &self.aria_label {
            initial_semantics = initial_semantics.with_label(label.clone());
        }
        cx.tree_mut().set_semantics(node, initial_semantics);

        let value_signal = self.value;
        let aria_label = self.aria_label;
        let patches = cx.patches();
        let mut previous_semantics = initial_text;

        cx.scope().create_effect(move || {
            let next = value_signal.get();
            let needs_semantics = previous_semantics != next;
            let needs_widget_sync = *synced_text.borrow() != next;
            if !needs_semantics && !needs_widget_sync {
                return;
            }
            if needs_semantics {
                previous_semantics = next.clone();
            }

            let mut queue = patches.borrow_mut();
            if needs_widget_sync {
                *synced_text.borrow_mut() = next.clone();
                let next_for_widget = next.clone();
                queue.update_widget(node, DirtyFlags::PAINT, move |w| {
                    if let Some(area) = w
                        .as_any_mut()
                        .and_then(|a| a.downcast_mut::<TextAreaWidget>())
                    {
                        area.sync_external_text(next_for_widget);
                    }
                });
            }
            if needs_semantics {
                let mut semantics = Semantics::new(Role::TextInput)
                    .with_value(next)
                    .with_focusable(true);
                if let Some(label) = &aria_label {
                    semantics = semantics.with_label(label.clone());
                }
                queue.set_semantics(node, semantics);
            }
        });

        node
    }
}
