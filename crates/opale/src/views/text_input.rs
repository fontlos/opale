//! Single-line editable declarative [`TextInput`] view with keyboard and IME support.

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
use opale_reactive::{Signal, untracked};
use opale_scene::color::Color;
use opale_scene::{Point, Rect, RoundedRect, Size};
use opale_text::{FontFamily, FontWeight, TextAlign, TextLayout, TextStyle};

use crate::mount::{MountCx, SharedTextSystem, View};
use crate::theme::{Theme, use_disabled, use_theme};

const CARET_WIDTH: f64 = 1.5;
const DEFAULT_INPUT_WIDTH: f64 = 240.0;
const SCROLL_MARGIN: f64 = 2.0;

type TextCallback = Box<dyn FnMut(&str)>;

#[derive(Clone, Copy, Debug, PartialEq)]
struct TextInputPalette {
    disabled: bool,
    color: Color,
    placeholder_color: Color,
    caret_color: Color,
    background: Color,
    border: (f64, Color),
    focus_border: (f64, Color),
    rounded: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreeditState {
    text: String,
    cursor: Option<(usize, usize)>,
}

/// Internal retained widget backing declarative [`TextInput`].
pub(super) struct TextInputWidget {
    text_system: SharedTextSystem,
    value: Signal<String>,
    synced_text: Rc<RefCell<String>>,
    text: String,
    placeholder: String,
    caret: usize,
    preedit: Option<PreeditState>,
    focused: bool,
    disabled: bool,
    scroll_x: f64,
    style: TextStyle,
    color: Color,
    placeholder_color: Color,
    caret_color: Color,
    background: Color,
    border: (f64, Color),
    focus_border: (f64, Color),
    rounded: f64,
    padding: EdgeInsets,
    width: Option<f64>,
    height: Option<f64>,
    on_change: Option<TextCallback>,
    on_submit: Option<TextCallback>,
    display_layout: Option<TextLayout>,
    showing_placeholder: bool,
    last_inner_width: f64,
    last_desired_height: f64,
}

impl TextInputWidget {
    fn apply_palette(&mut self, palette: TextInputPalette) {
        self.disabled = palette.disabled;
        self.color = palette.color;
        self.placeholder_color = palette.placeholder_color;
        self.caret_color = palette.caret_color;
        self.background = palette.background;
        self.border = palette.border;
        self.focus_border = palette.focus_border;
        self.rounded = palette.rounded;
    }

    fn desired_height(&self) -> f64 {
        let line_h = self
            .display_layout
            .as_ref()
            .map_or(f64::from(self.style.font_size), |l| {
                l.height().max(l.fallback_line_height())
            });
        self.height.unwrap_or(line_h + self.padding.vertical())
    }

    // 单行输入在固定高度或行高未变化时仅标 PAINT, 跳过整树重排.
    fn text_change_dirty_flags(&self) -> DirtyFlags {
        if self.height.is_some() || (self.desired_height() - self.last_desired_height).abs() < 1e-3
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
        if self.display_layout.is_some() {
            return;
        }
        let show_placeholder = self.text.is_empty() && !self.has_active_preedit();
        self.showing_placeholder = show_placeholder;

        let layout = if show_placeholder {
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
        let Some(layout) = &self.display_layout else {
            return Rect::new(0.0, 0.0, CARET_WIDTH, f64::from(self.style.font_size));
        };
        if self.showing_placeholder {
            let line_h = layout.height().max(layout.fallback_line_height());
            return Rect::new(0.0, 0.0, CARET_WIDTH, line_h);
        }
        let (_, _, display_caret) = self.composed_display();
        layout.caret_rect(display_caret, CARET_WIDTH)
    }

    fn update_scroll(&mut self, inner_width: f64) {
        if inner_width <= 0.0 {
            self.scroll_x = 0.0;
            return;
        }
        let caret_rect = self.caret_rect_in_text_space();
        if caret_rect.x1 > self.scroll_x + inner_width {
            self.scroll_x = (caret_rect.x1 - inner_width + SCROLL_MARGIN).max(0.0);
        } else if caret_rect.x0 < self.scroll_x {
            self.scroll_x = (caret_rect.x0 - SCROLL_MARGIN).max(0.0);
        }

        let text_width = self.display_layout.as_ref().map_or(0.0, TextLayout::width);
        let max_scroll = (text_width + CARET_WIDTH + SCROLL_MARGIN - inner_width).max(0.0);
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
        let bounds = cx.bounds();
        let inner_width = (bounds.width() - self.padding.horizontal()).max(0.0);
        let inner_height = (bounds.height() - self.padding.vertical()).max(0.0);
        self.last_inner_width = inner_width;
        self.update_scroll(inner_width);

        let caret = self.caret_rect_in_text_space();
        let origin_x = bounds.x0 + self.padding.left - self.scroll_x;
        let origin_y = bounds.y0 + self.padding.top + self.text_vertical_offset(inner_height);

        let min_x = bounds.x0 + self.padding.left;
        let max_x = (bounds.x1 - self.padding.right).max(min_x);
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
        // Tab 交由 UiTree 焦点遍历处理, 组合快捷键留待 M4/M5 选区与剪贴板扩展.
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
        let desired_w = self.width.unwrap_or(DEFAULT_INPUT_WIDTH);
        let desired_h = self.desired_height();
        self.last_desired_height = desired_h;
        let size = bc.constrain(Size::new(desired_w, desired_h));

        self.last_inner_width = (size.width - self.padding.horizontal()).max(0.0);
        self.update_scroll(self.last_inner_width);
        size
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        self.ensure_layout();
        let bounds = cx.bounds();
        let rrect = RoundedRect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1, self.rounded);

        if self.rounded > 0.0 {
            cx.scene().fill_rounded_rect(rrect, self.background);
        } else {
            cx.scene().fill_rect(bounds, self.background);
        }

        let show_focused = self.focused && !self.disabled;
        let (border_w, border_color) = if show_focused {
            self.focus_border
        } else {
            self.border
        };
        if border_w > 0.0 {
            let half = border_w * 0.5;
            let inset = Rect::new(
                bounds.x0 + half,
                bounds.y0 + half,
                (bounds.x1 - half).max(bounds.x0 + half),
                (bounds.y1 - half).max(bounds.y0 + half),
            );
            let stroke_rrect = RoundedRect::from_rect(inset, (self.rounded - half).max(0.0));
            cx.scene()
                .stroke_rounded_rect(stroke_rrect, border_w, border_color);
        }

        let inner = Rect::new(
            bounds.x0 + self.padding.left,
            bounds.y0 + self.padding.top,
            (bounds.x1 - self.padding.right).max(bounds.x0 + self.padding.left),
            (bounds.y1 - self.padding.bottom).max(bounds.y0 + self.padding.top),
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
            let brush_color = if self.showing_placeholder {
                self.placeholder_color
            } else {
                self.color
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
                    cx.scene().fill_rect(underline, self.caret_color);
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
            cx.scene().fill_rect(draw_caret, self.caret_color);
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
                let local = cx.to_local(*position);
                let inner_height = (cx.bounds().height() - self.padding.vertical()).max(0.0);
                let text_pt = Point::new(
                    local.x - self.padding.left + self.scroll_x,
                    local.y - self.padding.top - self.text_vertical_offset(inner_height),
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
/// and full IME composition (`Preedit` / `Commit` / `SetImeAllowed` / `SetImeArea`).
pub struct TextInput {
    value: Signal<String>,
    placeholder: String,
    style: TextStyle,
    color: Option<Color>,
    placeholder_color: Option<Color>,
    caret_color: Option<Color>,
    background: Option<Color>,
    border: Option<(f64, Color)>,
    focus_border: Option<(f64, Color)>,
    rounded: Option<f64>,
    padding: EdgeInsets,
    width: Option<f64>,
    height: Option<f64>,
    aria_label: Option<String>,
    on_change: Option<TextCallback>,
    on_submit: Option<TextCallback>,
}

/// Create a single-line [`TextInput`] bound two-way to `value`.
///
/// Colors and corner radius follow the active [`Theme`] and [`use_disabled`](crate::style::use_disabled)
/// automatically unless explicitly overridden.
pub fn text_input(value: Signal<String>) -> TextInput {
    TextInput {
        value,
        placeholder: String::new(),
        style: TextStyle::default().with_align(TextAlign::Start),
        color: None,
        placeholder_color: None,
        caret_color: None,
        background: None,
        border: None,
        focus_border: None,
        rounded: None,
        padding: EdgeInsets::symmetric(12.0, 9.0),
        width: Some(DEFAULT_INPUT_WIDTH),
        height: None,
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

    /// Set the font size in logical pixels.
    pub fn font_size(mut self, size: f32) -> Self {
        self.style = self.style.with_font_size(size);
        self
    }

    /// Set the primary font family.
    pub fn family(mut self, family: FontFamily) -> Self {
        self.style = self.style.with_family(family);
        self
    }

    /// Set the font weight.
    pub const fn weight(mut self, weight: FontWeight) -> Self {
        self.style.weight = weight;
        self
    }

    /// Set the text foreground color.
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Set the placeholder text color.
    pub const fn placeholder_color(mut self, color: Color) -> Self {
        self.placeholder_color = Some(color);
        self
    }

    /// Set the caret and IME preedit underline color.
    pub const fn caret_color(mut self, color: Color) -> Self {
        self.caret_color = Some(color);
        self
    }

    /// Set the input box background fill color.
    pub const fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    /// Set the unfocused border width and color.
    pub fn border(mut self, width: f64, color: Color) -> Self {
        self.border = Some((sanitize_non_negative(width), color));
        self
    }

    /// Set the focused border width and color.
    pub fn focus_border(mut self, width: f64, color: Color) -> Self {
        self.focus_border = Some((sanitize_non_negative(width), color));
        self
    }

    /// Set corner radius in logical pixels (defaults to `theme.radii.md`).
    pub fn rounded(mut self, radius: f64) -> Self {
        self.rounded = Some(sanitize_non_negative(radius));
        self
    }

    /// Set inner padding around the text area (`f64`, `(h, v)`, or [`EdgeInsets`]).
    pub fn padding(mut self, insets: impl Into<EdgeInsets>) -> Self {
        self.padding = insets.into();
        self
    }

    /// Set a fixed logical width.
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(sanitize_non_negative(width));
        self
    }

    /// Set a fixed logical height.
    pub fn height(mut self, height: f64) -> Self {
        self.height = Some(sanitize_non_negative(height));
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
        let theme = use_theme();
        let disabled = use_disabled();
        let initial_text = self.value.get_untracked();
        let initial_caret = initial_text.len();
        let synced_text = Rc::new(RefCell::new(initial_text.clone()));

        let color_override = self.color;
        let placeholder_override = self.placeholder_color;
        let caret_override = self.caret_color;
        let bg_override = self.background;
        let border_override = self.border;
        let focus_border_override = self.focus_border;
        let rounded_override = self.rounded;

        let resolve_palette = move || {
            let is_disabled = disabled.is_some_and(|d| d.get());
            theme.with(|t| {
                resolve_input_palette(
                    t,
                    is_disabled,
                    color_override,
                    placeholder_override,
                    caret_override,
                    bg_override,
                    border_override,
                    focus_border_override,
                    rounded_override,
                )
            })
        };
        let initial_palette = untracked(resolve_palette);

        let widget = TextInputWidget {
            text_system: cx.text_system(),
            value: self.value,
            synced_text: Rc::clone(&synced_text),
            text: initial_text.clone(),
            placeholder: self.placeholder,
            caret: initial_caret,
            preedit: None,
            focused: false,
            disabled: initial_palette.disabled,
            scroll_x: 0.0,
            style: self.style,
            color: initial_palette.color,
            placeholder_color: initial_palette.placeholder_color,
            caret_color: initial_palette.caret_color,
            background: initial_palette.background,
            border: initial_palette.border,
            focus_border: initial_palette.focus_border,
            rounded: initial_palette.rounded,
            padding: self.padding,
            width: self.width,
            height: self.height,
            on_change: self.on_change,
            on_submit: self.on_submit,
            display_layout: None,
            showing_placeholder: false,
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

        // 主题与禁用态变化仅更新绘制色板 (PAINT), 零重排且跳过挂载首帧冗余补丁.
        cx.bind_paint_with_initial(
            node,
            initial_palette,
            resolve_palette,
            |w: &mut TextInputWidget, palette| {
                w.apply_palette(palette);
            },
        );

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

#[allow(clippy::too_many_arguments)]
fn resolve_input_palette(
    theme: &Theme,
    is_disabled: bool,
    color: Option<Color>,
    placeholder_color: Option<Color>,
    caret_color: Option<Color>,
    background: Option<Color>,
    border: Option<(f64, Color)>,
    focus_border: Option<(f64, Color)>,
    rounded: Option<f64>,
) -> TextInputPalette {
    let c = &theme.colors;
    TextInputPalette {
        disabled: is_disabled,
        color: if is_disabled {
            c.text_disabled
        } else {
            color.unwrap_or(c.text)
        },
        placeholder_color: if is_disabled {
            c.text_disabled
        } else {
            placeholder_color.unwrap_or(c.text_muted)
        },
        caret_color: caret_color.unwrap_or(c.caret),
        background: if is_disabled {
            c.surface_elevated.with_alpha(0.55)
        } else {
            background.unwrap_or(c.backdrop)
        },
        border: if is_disabled {
            (1.0, c.border)
        } else {
            border.unwrap_or((1.0, c.border_strong))
        },
        focus_border: focus_border.unwrap_or((1.5, c.focus_ring)),
        rounded: rounded.unwrap_or(theme.radii.md),
    }
}

fn sanitize_non_negative(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let clamped = clamp_char_boundary(s, idx);
    s[..clamped]
        .char_indices()
        .next_back()
        .map_or(0, |(i, _)| i)
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let clamped = clamp_char_boundary(s, idx);
    s[clamped..]
        .chars()
        .next()
        .map_or(s.len(), |ch| clamped + ch.len_utf8())
}

// 单行输入过滤换行与 ASCII 控制字符, 保留空格与所有可打印 Unicode 字符.
fn sanitize_single_line(raw: &str) -> String {
    raw.chars().filter(|ch| !ch.is_control()).collect()
}
