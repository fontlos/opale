//! Single-line editable declarative [`TextInput`] view with keyboard, IME support,
//! and zero-effect [`TextInputTheme`](crate::style::TextInputTheme) resolution.

use std::any::Any;
use std::cell::RefCell;
use std::ops::Range;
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
    ElementState, ImeEvent, KeyEvent, LogicalKey, NamedKey, PointerButton,
};
use opale_reactive::Signal;
use opale_scene::{Point, Rect, Size};
use opale_text::{FontFamily, FontWeight, TextAlign, TextLayout, TextStyle};
use opale_theme::{ColorSpec, ControlSize, Theme};

use super::styled::{paint_rounded_box, sanitize_non_negative};
use crate::mount::{MountCx, SharedTextSystem, View};
use crate::theme::{ThemeStore, use_theme_store};

const SCROLL_MARGIN: f64 = 2.0;

type TextCallback = Box<dyn FnMut(&str)>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreeditState {
    text: String,
    cursor: Option<(usize, usize)>,
}

#[derive(Clone, Default)]
struct InputOverrides {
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
}

impl InputOverrides {
    fn resolve_text_style(&self, theme: &Theme, size: ControlSize) -> TextStyle {
        let size_style = theme.components.text_input.size_style(size);
        let family = self
            .family
            .clone()
            .unwrap_or_else(|| theme.typography.font_family.clone());
        let font_size = self.font_size.unwrap_or(size_style.font_size);
        let weight = self.weight.unwrap_or(FontWeight::NORMAL);

        TextStyle::default()
            .with_align(TextAlign::Start)
            .with_family(family)
            .with_font_size(font_size)
            .with_weight(weight)
    }
}

/// Internal retained widget backing declarative [`TextInput`].
pub(super) struct TextInputWidget {
    text_system: SharedTextSystem,
    theme: ThemeStore,
    control_size: ControlSize,
    overrides: InputOverrides,
    value: Signal<String>,
    synced_text: Rc<RefCell<String>>,
    text: String,
    placeholder: String,
    caret: usize,
    preedit: Option<PreeditState>,
    focused: bool,
    scroll_x: f64,
    style: TextStyle,
    cached_theme_layout_version: u64,
    on_change: Option<TextCallback>,
    on_submit: Option<TextCallback>,
    display_layout: Option<TextLayout>,
    last_inner_width: f64,
    last_desired_height: f64,
}

impl TextInputWidget {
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
        self.text.is_empty() && !self.has_active_preedit()
    }

    fn desired_height(&self) -> f64 {
        let (padding, min_height) = self.theme.with(|t| {
            let sz = t.components.text_input.size_style(self.control_size);
            (self.overrides.padding.unwrap_or(sz.padding), sz.min_height)
        });
        let line_h = self
            .display_layout
            .as_ref()
            .map_or(f64::from(self.style.font_size), |l| {
                l.height().max(l.fallback_line_height())
            });
        self.overrides
            .height
            .unwrap_or_else(|| (line_h + padding.vertical()).max(min_height))
    }

    // 单行输入在固定高度或行高未变化时仅标 PAINT, 跳过整树重排.
    fn text_change_dirty_flags(&self) -> DirtyFlags {
        if self.overrides.height.is_some()
            || (self.desired_height() - self.last_desired_height).abs() < 1e-3
        {
            DirtyFlags::PAINT
        } else {
            DirtyFlags::LAYOUT | DirtyFlags::PAINT
        }
    }

    fn sync_external_text(&mut self, next: String) {
        // 自身编辑写回 Signal 触发 Effect 回流时, 内容完全一致则跳过以保留光标与滚动偏移.
        if self.text == next {
            return;
        }
        self.text = next;
        self.caret = clamp_char_boundary(&self.text, self.caret);
        self.preedit = None;
        self.display_layout = None;
    }

    fn has_active_preedit(&self) -> bool {
        self.preedit.as_ref().is_some_and(|p| !p.text.is_empty())
    }

    // 生成用于排版的展示字符串, 返回 (展示文本, preedit 字节区间, 展示文本中的光标字节偏移).
    fn composed_display(&self) -> (String, Option<Range<usize>>, usize) {
        if let Some(preedit) = &self.preedit
            && !preedit.text.is_empty()
        {
            let caret = clamp_char_boundary(&self.text, self.caret);
            let mut composed = String::with_capacity(self.text.len() + preedit.text.len());
            composed.push_str(&self.text[..caret]);
            composed.push_str(&preedit.text);
            composed.push_str(&self.text[caret..]);

            let range = caret..(caret + preedit.text.len());
            let display_caret = match preedit.cursor {
                Some((_, end)) => caret + clamp_char_boundary(&preedit.text, end),
                None => range.end,
            };
            (composed, Some(range), display_caret)
        } else {
            let caret = clamp_char_boundary(&self.text, self.caret);
            (self.text.clone(), None, caret)
        }
    }

    fn ensure_layout(&mut self) {
        self.sync_themed_typography();
        if self.display_layout.is_some() {
            return;
        }
        let layout = if self.is_showing_placeholder() {
            self.text_system
                .borrow_mut()
                .layout(&self.placeholder, &self.style, None)
        } else {
            let (composed, _, _) = self.composed_display();
            self.text_system
                .borrow_mut()
                .layout(&composed, &self.style, None)
        };
        self.display_layout = Some(layout);
    }

    fn caret_rect_in_text_space(&self) -> Rect {
        let caret_width = self.effective_caret_width();
        let Some(layout) = &self.display_layout else {
            return Rect::new(0.0, 0.0, caret_width, f64::from(self.style.font_size));
        };
        if self.is_showing_placeholder() {
            let line_h = layout.height().max(layout.fallback_line_height());
            return Rect::new(0.0, 0.0, caret_width, line_h);
        }
        let (_, _, display_caret) = self.composed_display();
        layout.caret_rect(display_caret, caret_width)
    }

    fn update_scroll(&mut self, inner_width: f64) {
        if inner_width <= 0.0 {
            self.scroll_x = 0.0;
            return;
        }
        let caret_width = self.effective_caret_width();
        let caret_rect = self.caret_rect_in_text_space();
        if caret_rect.x1 > self.scroll_x + inner_width {
            self.scroll_x = (caret_rect.x1 - inner_width + SCROLL_MARGIN).max(0.0);
        } else if caret_rect.x0 < self.scroll_x {
            self.scroll_x = (caret_rect.x0 - SCROLL_MARGIN).max(0.0);
        }

        let text_width = self.display_layout.as_ref().map_or(0.0, TextLayout::width);
        let max_scroll = (text_width + caret_width + SCROLL_MARGIN - inner_width).max(0.0);
        self.scroll_x = self.scroll_x.min(max_scroll);
    }

    fn text_vertical_offset(&self, inner_height: f64) -> f64 {
        let line_h = self
            .display_layout
            .as_ref()
            .map_or(f64::from(self.style.font_size), |l| {
                l.height().max(l.fallback_line_height())
            });
        ((inner_height - line_h).max(0.0)) * 0.5
    }

    fn emit_ime_area(&mut self, cx: &mut EventCx<'_>) {
        self.ensure_layout();
        let padding = self.effective_padding();
        let bounds = cx.bounds();
        let inner_width = (bounds.width() - padding.horizontal()).max(0.0);
        let inner_height = (bounds.height() - padding.vertical()).max(0.0);
        self.last_inner_width = inner_width;
        self.update_scroll(inner_width);

        let caret = self.caret_rect_in_text_space();
        let origin_x = bounds.x0 + padding.left - self.scroll_x;
        let origin_y = bounds.y0 + padding.top + self.text_vertical_offset(inner_height);

        let min_x = bounds.x0 + padding.left;
        let max_x = (bounds.x1 - padding.right).max(min_x);
        let x0 = (origin_x + caret.x0).clamp(min_x, max_x);
        let y0 = origin_y + caret.y0;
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
        *self.synced_text.borrow_mut() = self.text.clone();
        let _ = self.value.try_set(self.text.clone());
        if let Some(cb) = self.on_change.as_mut() {
            cb(&self.text);
        }
        self.emit_ime_area(cx);
        let dirty = self.text_change_dirty_flags();
        cx.mark_dirty(dirty);
    }

    fn insert_text(&mut self, raw: &str, cx: &mut EventCx<'_>) -> bool {
        let clean = sanitize_single_line(raw);
        if clean.is_empty() {
            return false;
        }
        let caret = clamp_char_boundary(&self.text, self.caret);
        self.text.insert_str(caret, &clean);
        self.caret = caret + clean.len();
        self.commit_text_change(cx);
        true
    }

    fn handle_key(&mut self, key: &KeyEvent, cx: &mut EventCx<'_>) {
        if key.state != ElementState::Pressed {
            return;
        }
        // Tab 交由 UiTree 焦点遍历处理, 组合快捷键留待 M5 选区与剪贴板扩展.
        if key.logical_key == LogicalKey::Named(NamedKey::Tab) {
            return;
        }
        if key.modifiers.control || key.modifiers.meta || key.modifiers.alt {
            return;
        }

        match &key.logical_key {
            LogicalKey::Named(NamedKey::Backspace) => {
                if self.caret > 0 {
                    let prev = prev_char_boundary(&self.text, self.caret);
                    self.text.drain(prev..self.caret);
                    self.caret = prev;
                    self.commit_text_change(cx);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::Delete) => {
                if self.caret < self.text.len() {
                    let next = next_char_boundary(&self.text, self.caret);
                    self.text.drain(self.caret..next);
                    self.commit_text_change(cx);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::ArrowLeft) => {
                let next = prev_char_boundary(&self.text, self.caret);
                if next != self.caret {
                    self.caret = next;
                    self.emit_ime_area(cx);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::ArrowRight) => {
                let next = next_char_boundary(&self.text, self.caret);
                if next != self.caret {
                    self.caret = next;
                    self.emit_ime_area(cx);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::Home) => {
                if self.caret != 0 {
                    self.caret = 0;
                    self.emit_ime_area(cx);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::End) => {
                let end = self.text.len();
                if self.caret != end {
                    self.caret = end;
                    self.emit_ime_area(cx);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::Enter) => {
                if let Some(cb) = self.on_submit.as_mut() {
                    cb(&self.text);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::Space) => {
                let text = key.text.as_deref().unwrap_or(" ");
                self.insert_text(text, cx);
                cx.stop_propagation();
            }
            LogicalKey::Character(ch) => {
                let text = key.text.as_deref().unwrap_or(ch.as_str());
                if self.insert_text(text, cx) {
                    cx.stop_propagation();
                }
            }
            _ => {
                if let Some(text) = key.text.as_deref()
                    && self.insert_text(text, cx)
                {
                    cx.stop_propagation();
                }
            }
        }
    }

    fn handle_ime(&mut self, ime: &ImeEvent, cx: &mut EventCx<'_>) {
        match ime {
            ImeEvent::Enabled => {
                self.emit_ime_area(cx);
            }
            ImeEvent::Preedit { text, cursor } => {
                let clean = sanitize_single_line(text);
                if clean.is_empty() {
                    self.preedit = None;
                } else {
                    self.preedit = Some(PreeditState {
                        text: clean,
                        cursor: *cursor,
                    });
                }
                self.display_layout = None;
                self.emit_ime_area(cx);
                let dirty = self.text_change_dirty_flags();
                cx.mark_dirty(dirty);
                cx.stop_propagation();
            }
            ImeEvent::Commit(text) => {
                let had_preedit = self.preedit.take().is_some();
                if !self.insert_text(text, cx) && had_preedit {
                    self.display_layout = None;
                    self.emit_ime_area(cx);
                    let dirty = self.text_change_dirty_flags();
                    cx.mark_dirty(dirty);
                }
                cx.stop_propagation();
            }
            ImeEvent::Disabled if self.preedit.take().is_some() => {
                self.display_layout = None;
                self.ensure_layout();
                self.update_scroll(self.last_inner_width);
                let dirty = self.text_change_dirty_flags();
                cx.mark_dirty(dirty);
            }
            _ => {}
        }
    }
}

impl Widget for TextInputWidget {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        self.ensure_layout();
        let padding = self.effective_padding();
        let desired_w = self
            .overrides
            .width
            .unwrap_or_else(|| self.theme.with(|t| t.components.text_input.default_width));
        let desired_h = self.desired_height();
        self.last_desired_height = desired_h;
        let size = bc.constrain(Size::new(desired_w, desired_h));

        self.last_inner_width = (size.width - padding.horizontal()).max(0.0);
        self.update_scroll(self.last_inner_width);
        size
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        self.ensure_layout();
        let bounds = cx.bounds();
        let is_disabled = cx.is_disabled();
        let show_focused = self.focused && !is_disabled;
        let padding = self.effective_padding();

        let (rounded, background, border, text_color, placeholder_color, caret_color) =
            self.theme.with(|t| {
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

        let text_origin = Point::new(
            inner.x0 - self.scroll_x,
            inner.y0 + self.text_vertical_offset(inner.height()),
        );
        let (_, preedit_range, _) = self.composed_display();
        let caret_rect = self.caret_rect_in_text_space();

        cx.scene().push_clip_rect(inner);
        if let Some(layout) = &self.display_layout {
            let brush_color = if self.is_showing_placeholder() {
                placeholder_color
            } else {
                text_color
            };
            layout.paint(cx.scene(), text_origin, brush_color);

            // IME 预编辑区间绘制细下划线提示用户正在组合输入.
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
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        bounds.contains(point)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<CursorIcon> {
        Some(CursorIcon::Text)
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        if cx.phase() != EventPhase::Target {
            return;
        }
        match event {
            UiEvent::PointerDown {
                button: PointerButton::Left,
                position,
                ..
            } => {
                cx.request_focus();
                // 若点击时存在未提交的 IME preedit, 先取消 preedit 再按真实文本重算命中光标.
                let cleared_preedit = self.preedit.take().is_some();
                if cleared_preedit {
                    self.display_layout = None;
                }
                self.ensure_layout();
                let padding = self.effective_padding();
                let local = cx.to_local(*position);
                let inner_height = (cx.bounds().height() - padding.vertical()).max(0.0);
                let text_pt = Point::new(
                    local.x - padding.left + self.scroll_x,
                    local.y - padding.top - self.text_vertical_offset(inner_height),
                );
                if self.text.is_empty() {
                    self.caret = 0;
                } else if let Some(layout) = &self.display_layout {
                    let hit = layout.hit_test(text_pt);
                    self.caret = clamp_char_boundary(&self.text, hit);
                }
                self.emit_ime_area(cx);
                if cleared_preedit {
                    let dirty = self.text_change_dirty_flags();
                    cx.mark_dirty(dirty);
                } else {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            UiEvent::FocusIn => {
                self.focused = true;
                cx.push_command(HostCommand::SetImeAllowed {
                    window: cx.window_id(),
                    allowed: true,
                });
                self.emit_ime_area(cx);
                cx.mark_dirty(DirtyFlags::PAINT);
            }
            UiEvent::FocusOut => {
                self.focused = false;
                let had_preedit = self.preedit.take().is_some();
                cx.push_command(HostCommand::SetImeAllowed {
                    window: cx.window_id(),
                    allowed: false,
                });
                if had_preedit {
                    self.display_layout = None;
                    self.ensure_layout();
                    self.update_scroll(self.last_inner_width);
                    let dirty = self.text_change_dirty_flags();
                    cx.mark_dirty(dirty);
                } else {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
            }
            UiEvent::WindowFocused(false) => {
                if self.preedit.take().is_some() {
                    self.display_layout = None;
                    self.ensure_layout();
                    self.update_scroll(self.last_inner_width);
                    let dirty = self.text_change_dirty_flags();
                    cx.mark_dirty(dirty);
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

/// Declarative single-line editable text input bound directly to a writable [`Signal<String>`].
///
/// Supports pointer caret placement, keyboard editing (`Backspace`, `Delete`,
/// `ArrowLeft`, `ArrowRight`, `Home`, `End`, `Enter`), horizontal scroll clipping,
/// semantic [`ControlSize`]s, and full IME composition with zero theme effects.
pub struct TextInput {
    value: Signal<String>,
    placeholder: String,
    control_size: ControlSize,
    overrides: InputOverrides,
    aria_label: Option<String>,
    on_change: Option<TextCallback>,
    on_submit: Option<TextCallback>,
}

/// Create a single-line [`TextInput`] bound two-way to `value`.
///
/// Colors, padding, min-height, font size, and corner radius follow `theme.components.text_input`
/// and `PaintCx::is_disabled()` automatically unless explicitly overridden.
pub fn text_input(value: Signal<String>) -> TextInput {
    TextInput {
        value,
        placeholder: String::new(),
        control_size: ControlSize::Md,
        overrides: InputOverrides::default(),
        aria_label: None,
        on_change: None,
        on_submit: None,
    }
}

impl TextInput {
    /// Set placeholder text shown when the input is empty and has no active IME preedit.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Select a semantic [`ControlSize`] resolved from `theme.components.text_input`.
    pub const fn control_size(mut self, size: ControlSize) -> Self {
        self.control_size = size;
        self
    }

    /// Convenience shortcut for [`ControlSize::Sm`] (compact input).
    pub const fn sm(self) -> Self {
        self.control_size(ControlSize::Sm)
    }

    /// Convenience shortcut for [`ControlSize::Md`] (standard input).
    pub const fn md(self) -> Self {
        self.control_size(ControlSize::Md)
    }

    /// Convenience shortcut for [`ControlSize::Lg`] (prominent input).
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

    /// Override the text foreground color (`Color` or [`ColorToken`](crate::style::ColorToken)).
    pub fn color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.overrides.color = Some(color.into());
        self
    }

    /// Override the placeholder text color (`Color` or [`ColorToken`](crate::style::ColorToken)).
    pub fn placeholder_color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.overrides.placeholder_color = Some(color.into());
        self
    }

    /// Override the caret and IME preedit underline color.
    pub fn caret_color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.overrides.caret_color = Some(color.into());
        self
    }

    /// Override the input box background fill color.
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

    /// Override inner padding around the text area (`f64`, `(h, v)`, or [`EdgeInsets`]).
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

    /// Register a callback invoked when the user presses `Enter`.
    pub fn on_submit(mut self, cb: impl FnMut(&str) + 'static) -> Self {
        self.on_submit = Some(Box::new(cb));
        self
    }
}

impl View for TextInput {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let theme = use_theme_store();
        let initial_text = self.value.get_untracked();
        let initial_caret = initial_text.len();
        let synced_text = Rc::new(RefCell::new(initial_text.clone()));
        let style = theme.with(|t| self.overrides.resolve_text_style(t, self.control_size));
        let cached_theme_layout_version = theme.layout_version();

        let widget = TextInputWidget {
            text_system: cx.text_system(),
            theme,
            control_size: self.control_size,
            overrides: self.overrides,
            value: self.value,
            synced_text: Rc::clone(&synced_text),
            text: initial_text.clone(),
            placeholder: self.placeholder,
            caret: initial_caret,
            preedit: None,
            focused: false,
            scroll_x: 0.0,
            style,
            cached_theme_layout_version,
            on_change: self.on_change,
            on_submit: self.on_submit,
            display_layout: None,
            last_inner_width: 0.0,
            last_desired_height: 0.0,
        };
        let node = cx.create_node(widget);

        let mut initial_semantics = Semantics::new(Role::TextInput)
            .with_value(initial_text.clone())
            .with_focusable(true);
        if let Some(label) = &self.aria_label {
            initial_semantics = initial_semantics.with_label(label.clone());
        }
        cx.tree_mut().set_semantics(node, initial_semantics);

        // 监听外部对 Signal<String> 的变更并同步语义值与文本缓冲区;
        // 首次挂载与自身编辑回显已与 synced_text/initial_semantics 一致, 跳过冗余补丁.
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
                queue.update_widget(node, DirtyFlags::LAYOUT | DirtyFlags::PAINT, move |w| {
                    if let Some(input) = w
                        .as_any_mut()
                        .and_then(|a| a.downcast_mut::<TextInputWidget>())
                    {
                        input.sync_external_text(next_for_widget);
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

fn sanitize_single_line(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
        .collect()
}

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let i = clamp_char_boundary(s, idx);
    if i == 0 {
        return 0;
    }
    s[..i].char_indices().next_back().map_or(0, |(pos, _)| pos)
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let i = clamp_char_boundary(s, idx);
    if i >= s.len() {
        return s.len();
    }
    let ch_len = s[i..].chars().next().map_or(0, char::len_utf8);
    i + ch_len
}
