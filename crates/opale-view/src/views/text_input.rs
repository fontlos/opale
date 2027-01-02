//! Single-line editable declarative [`TextInput`] view with keyboard, IME support,
//! and zero-effect [`TextInputTheme`](opale_theme::TextInputTheme) resolution.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use opale_core::NodeId;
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
use opale_scene::{Point, Rect, Size, Vec2};
use opale_text::{FontFamily, FontWeight, TextLayout, TextStyle};
use opale_theme::{ColorSpec, ControlSize};

use super::common::sanitize_non_negative;
use super::text_edit::TextEditState;
use super::text_field::{
    CommonKeyOutcome, TextCallback, TextFieldOverrides, handle_common_text_key,
    mount_text_field_sync, paint_text_field_contents, push_ime_area_command,
    resolve_text_field_chrome,
};
use crate::mount::{MountCx, SharedTextSystem, View};
use crate::theme::{ThemeStore, use_theme_store};

const SCROLL_MARGIN: f64 = 2.0;

/// Internal retained widget backing declarative [`TextInput`].
pub(super) struct TextInputWidget {
    text_system: SharedTextSystem,
    theme: ThemeStore,
    control_size: ControlSize,
    overrides: TextFieldOverrides,
    value: Signal<String>,
    synced_text: Rc<RefCell<String>>,
    edit: TextEditState,
    placeholder: String,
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
        let next = self.theme.with(|t| {
            self.overrides
                .resolve_text_style(t, self.control_size, false)
        });
        if self.style != next {
            self.style = next;
            self.display_layout = None;
        }
    }

    fn is_showing_placeholder(&self) -> bool {
        self.edit.text().is_empty() && !self.edit.has_active_preedit()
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
        // 自身编辑写回 Signal 触发 Effect 回流时, 内容完全一致则跳过以保留光标, 选区与滚动偏移.
        if self.edit.sync_external(next) {
            self.display_layout = None;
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
            let (composed, _, _) = self.edit.composed_display();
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
        let (_, _, display_caret) = self.edit.composed_display();
        layout.caret_rect_at(display_caret, caret_width)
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
        let v_offset = self.text_vertical_offset(inner_height);
        push_ime_area_command(
            cx,
            bounds,
            padding,
            caret,
            Vec2::new(self.scroll_x, 0.0),
            v_offset,
            false,
        );
    }

    fn commit_text_change(&mut self, cx: &mut EventCx<'_>) {
        self.display_layout = None;
        let snapshot = self.edit.text().to_owned();
        *self.synced_text.borrow_mut() = snapshot.clone();
        let _ = self.value.try_set(snapshot);
        if let Some(cb) = self.on_change.as_mut() {
            cb(self.edit.text());
        }
        self.emit_ime_area(cx);
        let dirty = self.text_change_dirty_flags();
        cx.mark_dirty(dirty);
    }

    fn handle_key(&mut self, key: &KeyEvent, cx: &mut EventCx<'_>) {
        if key.state != ElementState::Pressed {
            return;
        }
        // Tab 交由 UiTree 焦点遍历处理.
        if key.logical_key == LogicalKey::Named(NamedKey::Tab) {
            return;
        }

        match handle_common_text_key(&mut self.edit, key) {
            CommonKeyOutcome::TextChanged => {
                self.commit_text_change(cx);
                cx.stop_propagation();
                return;
            }
            CommonKeyOutcome::SelectionChanged => {
                self.emit_ime_area(cx);
                cx.mark_dirty(DirtyFlags::PAINT);
                cx.stop_propagation();
                return;
            }
            CommonKeyOutcome::Consumed => {
                cx.stop_propagation();
                return;
            }
            CommonKeyOutcome::Unhandled => {}
        }

        let primary = key.modifiers.is_primary();
        let extend = key.modifiers.shift;
        match &key.logical_key {
            LogicalKey::Named(NamedKey::Home) => {
                if self.edit.move_line_start(None, extend) {
                    self.emit_ime_area(cx);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::End) => {
                if self.edit.move_line_end(None, extend) {
                    self.emit_ime_area(cx);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            LogicalKey::Named(NamedKey::Enter) if !primary && !key.modifiers.alt => {
                if let Some(cb) = self.on_submit.as_mut() {
                    cb(self.edit.text());
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn handle_ime(&mut self, ime: &ImeEvent, cx: &mut EventCx<'_>) {
        match ime {
            ImeEvent::Enabled => {
                self.emit_ime_area(cx);
            }
            ImeEvent::Preedit { text, cursor } => {
                self.edit.set_preedit(text, *cursor);
                self.display_layout = None;
                self.emit_ime_area(cx);
                let dirty = self.text_change_dirty_flags();
                cx.mark_dirty(dirty);
                cx.stop_propagation();
            }
            ImeEvent::Commit(text) => {
                let had_preedit = self.edit.clear_preedit();
                if self.edit.replace_selection(text) {
                    self.commit_text_change(cx);
                } else if had_preedit {
                    self.display_layout = None;
                    self.emit_ime_area(cx);
                    let dirty = self.text_change_dirty_flags();
                    cx.mark_dirty(dirty);
                }
                cx.stop_propagation();
            }
            ImeEvent::Disabled if self.edit.clear_preedit() => {
                self.display_layout = None;
                self.ensure_layout();
                self.update_scroll(self.last_inner_width);
                let dirty = self.text_change_dirty_flags();
                cx.mark_dirty(dirty);
            }
            _ => {}
        }
    }

    fn pointer_to_text_point(&self, cx: &EventCx<'_>, position: Point) -> Point {
        let padding = self.effective_padding();
        let local = cx.to_local(position);
        let inner_height = (cx.bounds().height() - padding.vertical()).max(0.0);
        Point::new(
            local.x - padding.left + self.scroll_x,
            local.y - padding.top - self.text_vertical_offset(inner_height),
        )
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

        let chrome = self.theme.with(|t| {
            resolve_text_field_chrome(
                t,
                self.control_size,
                &self.overrides,
                is_disabled,
                show_focused,
            )
        });

        let inner_height = (bounds.height() - padding.vertical()).max(0.0);
        let text_origin = Point::new(
            bounds.x0 + padding.left - self.scroll_x,
            bounds.y0 + padding.top + self.text_vertical_offset(inner_height),
        );
        let caret_rect = self.caret_rect_in_text_space();

        paint_text_field_contents(
            cx.scene(),
            bounds,
            padding,
            text_origin,
            self.display_layout.as_ref(),
            &self.edit,
            self.is_showing_placeholder(),
            show_focused,
            caret_rect,
            chrome,
        );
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
                pointer,
                button: PointerButton::Left,
                position,
                modifiers,
                ..
            } => {
                cx.request_focus();
                // 若点击时存在未提交的 IME preedit, 先取消 preedit 再按真实文本重算命中光标.
                let had_preedit = self.edit.clear_preedit();
                if had_preedit {
                    self.display_layout = None;
                }
                self.ensure_layout();
                let text_pt = self.pointer_to_text_point(cx, *position);
                let outcome =
                    self.edit
                        .pointer_down(self.display_layout.as_ref(), text_pt, modifiers.shift);
                if self.edit.is_pointer_selecting() {
                    cx.capture_pointer(*pointer);
                }
                self.emit_ime_area(cx);
                if had_preedit || outcome.cleared_preedit {
                    let dirty = self.text_change_dirty_flags();
                    cx.mark_dirty(dirty);
                } else {
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            UiEvent::PointerMove { position, .. } if self.edit.is_pointer_selecting() => {
                self.ensure_layout();
                let text_pt = self.pointer_to_text_point(cx, *position);
                if self
                    .edit
                    .pointer_drag(self.display_layout.as_ref(), text_pt)
                {
                    self.emit_ime_area(cx);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                cx.stop_propagation();
            }
            UiEvent::PointerUp {
                button: PointerButton::Left,
                ..
            } if self.edit.is_pointer_selecting() => {
                self.edit.pointer_up();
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
                self.edit.pointer_up();
                let had_preedit = self.edit.clear_preedit();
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
                self.edit.pointer_up();
                if self.edit.clear_preedit() {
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
    overrides: TextFieldOverrides,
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
        overrides: TextFieldOverrides::default(),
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

    /// Override the text foreground color (`Color` or [`ColorToken`](opale_theme::ColorToken)).
    pub fn color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.overrides.color = Some(color.into());
        self
    }

    /// Override the placeholder text color (`Color` or [`ColorToken`](opale_theme::ColorToken)).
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
        let synced_text = Rc::new(RefCell::new(initial_text.clone()));
        let style = theme.with(|t| {
            self.overrides
                .resolve_text_style(t, self.control_size, false)
        });
        let cached_theme_layout_version = theme.layout_version();

        let widget = TextInputWidget {
            text_system: cx.text_system(),
            theme,
            control_size: self.control_size,
            overrides: self.overrides,
            value: self.value,
            synced_text: Rc::clone(&synced_text),
            edit: TextEditState::single_line(initial_text.clone()),
            placeholder: self.placeholder,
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

        mount_text_field_sync(
            cx,
            node,
            self.value,
            synced_text,
            self.aria_label,
            initial_text,
            DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            TextInputWidget::sync_external_text,
        );

        node
    }
}
