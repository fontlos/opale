//! Shared style resolution, content painting, IME area calculation, common key handling,
//! and reactive signal synchronization powering [`TextInput`](super::TextInput) and
//! [`TextArea`](super::TextArea).

use std::cell::RefCell;
use std::rc::Rc;

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::layout::EdgeInsets;
use opale_core::tree::DirtyFlags;
use opale_core::widget::{EventCx, Widget};
use opale_platform::HostCommand;
use opale_platform::event::{KeyEvent, LogicalKey, NamedKey};
use opale_reactive::Signal;
use opale_scene::{Color, Point, Rect, Scene, Vec2};
use opale_text::{FontFamily, FontWeight, LineHeight, TextAlign, TextLayout, TextStyle};
use opale_theme::{ColorSpec, ControlSize, Theme};

use super::common::paint_rounded_box;
use super::text_edit::TextEditState;
use crate::mount::MountCx;

pub(super) type TextCallback = Box<dyn FnMut(&str)>;

/// Sparse per-instance visual and typographic overrides shared by `TextInput` and `TextArea`.
#[derive(Clone, Default)]
pub(super) struct TextFieldOverrides {
    pub(super) color: Option<ColorSpec>,
    pub(super) placeholder_color: Option<ColorSpec>,
    pub(super) caret_color: Option<ColorSpec>,
    pub(super) background: Option<ColorSpec>,
    pub(super) border: Option<(f64, ColorSpec)>,
    pub(super) focus_border: Option<(f64, ColorSpec)>,
    pub(super) rounded: Option<f64>,
    pub(super) padding: Option<EdgeInsets>,
    pub(super) width: Option<f64>,
    pub(super) height: Option<f64>,
    pub(super) font_size: Option<f32>,
    pub(super) family: Option<FontFamily>,
    pub(super) weight: Option<FontWeight>,
    pub(super) line_height: Option<LineHeight>,
}

impl TextFieldOverrides {
    pub(super) fn resolve_text_style(
        &self,
        theme: &Theme,
        size: ControlSize,
        use_body_line_height: bool,
    ) -> TextStyle {
        let size_style = theme.components.text_input.size_style(size);
        let family = self
            .family
            .clone()
            .unwrap_or_else(|| theme.typography.font_family.clone());
        let font_size = self.font_size.unwrap_or(size_style.font_size);
        let weight = self.weight.unwrap_or(FontWeight::NORMAL);

        let mut style = TextStyle::default()
            .with_align(TextAlign::Start)
            .with_family(family)
            .with_font_size(font_size)
            .with_weight(weight);
        if use_body_line_height {
            let line_height = self
                .line_height
                .unwrap_or(theme.typography.body.line_height);
            style = style.with_line_height(line_height);
        } else if let Some(line_height) = self.line_height {
            style = style.with_line_height(line_height);
        }
        style
    }
}

/// Resolved concrete paint colors and corner radius for one text field frame.
#[derive(Clone, Copy)]
pub(super) struct ResolvedTextFieldChrome {
    pub(super) rounded: f64,
    pub(super) background: Color,
    pub(super) border: (f64, Color),
    pub(super) text_color: Color,
    pub(super) placeholder_color: Color,
    pub(super) caret_color: Color,
    pub(super) selection_color: Color,
}

pub(super) fn resolve_text_field_chrome(
    t: &Theme,
    control_size: ControlSize,
    overrides: &TextFieldOverrides,
    is_disabled: bool,
    show_focused: bool,
) -> ResolvedTextFieldChrome {
    let ti = &t.components.text_input;
    let sz = ti.size_style(control_size);
    let rounded = overrides.rounded.unwrap_or(sz.radius);
    let background = if is_disabled {
        overrides.background.map_or(ti.background_disabled, |c| {
            c.resolve(&t.colors).with_alpha(0.55)
        })
    } else {
        overrides
            .background
            .map_or(ti.background, |c| c.resolve(&t.colors))
    };
    let border = if show_focused {
        overrides
            .focus_border
            .map_or(ti.focus_border, |(w, c)| (w, c.resolve(&t.colors)))
    } else if is_disabled {
        ti.border_disabled
    } else {
        overrides
            .border
            .map_or(ti.border, |(w, c)| (w, c.resolve(&t.colors)))
    };
    let text_color = if is_disabled {
        ti.text_disabled
    } else {
        overrides.color.map_or(ti.text, |c| c.resolve(&t.colors))
    };
    let placeholder_color = if is_disabled {
        ti.text_disabled
    } else {
        overrides
            .placeholder_color
            .map_or(ti.placeholder, |c| c.resolve(&t.colors))
    };
    let caret_color = overrides
        .caret_color
        .map_or(ti.caret, |c| c.resolve(&t.colors));
    ResolvedTextFieldChrome {
        rounded,
        background,
        border,
        text_color,
        placeholder_color,
        caret_color,
        selection_color: ti.selection,
    }
}

/// Paint the outer rounded box, clipped selection highlights, shaped text/placeholder,
/// IME preedit underlines, and active caret for a text field.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_text_field_contents(
    scene: &mut Scene,
    bounds: Rect,
    padding: EdgeInsets,
    text_origin: Point,
    layout: Option<&TextLayout>,
    edit: &TextEditState,
    showing_placeholder: bool,
    show_focused: bool,
    caret_rect: Rect,
    chrome: ResolvedTextFieldChrome,
) {
    paint_rounded_box(
        scene,
        bounds,
        chrome.rounded,
        None,
        Some(chrome.background),
        Some(chrome.border),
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

    let (_, preedit_range, _) = edit.composed_display();

    scene.push_clip_rect(inner);
    if let Some(layout) = layout {
        // 文本选区高亮绘制于字形之下, 保证文字轮廓清晰可读.
        if show_focused
            && !showing_placeholder
            && !edit.has_active_preedit()
            && edit.has_selection()
        {
            for seg in layout.selection_rects(edit.anchor(), edit.focus()) {
                let highlight = Rect::new(
                    text_origin.x + seg.x0,
                    text_origin.y + seg.y0,
                    text_origin.x + seg.x1,
                    text_origin.y + seg.y1,
                );
                scene.fill_rect(highlight, chrome.selection_color);
            }
        }

        let brush_color = if showing_placeholder {
            chrome.placeholder_color
        } else {
            chrome.text_color
        };
        layout.paint(scene, text_origin, brush_color);

        // IME 预编辑区间绘制细下划线提示用户正在组合输入.
        if let Some(range) = preedit_range {
            for seg in layout.range_rects(range) {
                let underline = Rect::new(
                    text_origin.x + seg.x0,
                    text_origin.y + seg.y1 - 1.5,
                    text_origin.x + seg.x1,
                    text_origin.y + seg.y1,
                );
                scene.fill_rect(underline, chrome.caret_color);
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
        scene.fill_rect(draw_caret, chrome.caret_color);
    }
    scene.pop_layer();
}

/// Emit `HostCommand::SetImeArea` for the current caret rectangle in window coordinates.
pub(super) fn push_ime_area_command(
    cx: &mut EventCx<'_>,
    bounds: Rect,
    padding: EdgeInsets,
    caret: Rect,
    scroll: Vec2,
    vertical_offset: f64,
    clamp_y: bool,
) {
    let origin_x = bounds.x0 + padding.left - scroll.x;
    let origin_y = bounds.y0 + padding.top + vertical_offset - scroll.y;

    let min_x = bounds.x0 + padding.left;
    let max_x = (bounds.x1 - padding.right).max(min_x);
    let x0 = (origin_x + caret.x0).clamp(min_x, max_x);

    let raw_y0 = origin_y + caret.y0;
    let y0 = if clamp_y {
        let min_y = bounds.y0 + padding.top;
        let max_y = (bounds.y1 - padding.bottom).max(min_y);
        raw_y0.clamp(min_y, max_y)
    } else {
        raw_y0
    };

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

/// Result of running shared key-editing shortcuts (`Ctrl/Cmd+A`, `Backspace`, `Delete`,
/// `ArrowLeft`, `ArrowRight`, printable character insertion).
pub(super) enum CommonKeyOutcome {
    /// Key is not handled by shared logic (e.g. `Home`, `End`, `Enter`, vertical arrows).
    Unhandled,
    /// Key was consumed without modifying buffer or caret.
    Consumed,
    /// Text buffer changed; caller must sync signal, callback, IME area, and dirty flags.
    TextChanged,
    /// Caret or selection changed; caller must update IME area and mark `PAINT`.
    SelectionChanged,
}

/// Handle editing keys shared identically between `TextInput` and `TextArea`.
pub(super) fn handle_common_text_key(edit: &mut TextEditState, key: &KeyEvent) -> CommonKeyOutcome {
    let primary = key.modifiers.is_primary();
    let by_word = primary || key.modifiers.alt;
    let extend = key.modifiers.shift;

    // 主快捷键组合: Ctrl/Cmd + A 全选.
    if primary
        && !key.modifiers.alt
        && let LogicalKey::Character(ch) = &key.logical_key
        && ch.eq_ignore_ascii_case("a")
    {
        return if edit.select_all() {
            CommonKeyOutcome::SelectionChanged
        } else {
            CommonKeyOutcome::Consumed
        };
    }

    match &key.logical_key {
        LogicalKey::Named(NamedKey::Backspace) => {
            if edit.delete_backward(by_word) {
                CommonKeyOutcome::TextChanged
            } else {
                CommonKeyOutcome::Consumed
            }
        }
        LogicalKey::Named(NamedKey::Delete) => {
            if edit.delete_forward(by_word) {
                CommonKeyOutcome::TextChanged
            } else {
                CommonKeyOutcome::Consumed
            }
        }
        LogicalKey::Named(NamedKey::ArrowLeft) => {
            if edit.move_left(by_word, extend) {
                CommonKeyOutcome::SelectionChanged
            } else {
                CommonKeyOutcome::Consumed
            }
        }
        LogicalKey::Named(NamedKey::ArrowRight) => {
            if edit.move_right(by_word, extend) {
                CommonKeyOutcome::SelectionChanged
            } else {
                CommonKeyOutcome::Consumed
            }
        }
        LogicalKey::Named(NamedKey::Space)
            if !key.modifiers.control && !key.modifiers.meta && !key.modifiers.alt =>
        {
            let text = key.text.as_deref().unwrap_or(" ");
            if edit.replace_selection(text) {
                CommonKeyOutcome::TextChanged
            } else {
                CommonKeyOutcome::Consumed
            }
        }
        LogicalKey::Character(ch)
            if !key.modifiers.control && !key.modifiers.meta && !key.modifiers.alt =>
        {
            let text = key.text.as_deref().unwrap_or(ch.as_str());
            if edit.replace_selection(text) {
                CommonKeyOutcome::TextChanged
            } else {
                CommonKeyOutcome::Unhandled
            }
        }
        LogicalKey::Named(_) => CommonKeyOutcome::Unhandled,
        _ if !key.modifiers.control && !key.modifiers.meta && !key.modifiers.alt => {
            if let Some(text) = key.text.as_deref()
                && edit.replace_selection(text)
            {
                CommonKeyOutcome::TextChanged
            } else {
                CommonKeyOutcome::Unhandled
            }
        }
        _ => CommonKeyOutcome::Unhandled,
    }
}

pub(super) fn text_field_semantics(aria_label: &Option<String>, value: String) -> Semantics {
    let mut sem = Semantics::new(Role::TextInput)
        .with_value(value)
        .with_focusable(true);
    if let Some(label) = aria_label {
        sem = sem.with_label(label.clone());
    }
    sem
}

/// Set initial `Role::TextInput` semantics and bind the deduplicated external `Signal<String>` sync effect.
#[allow(clippy::too_many_arguments)]
pub(super) fn mount_text_field_sync<W: Widget + 'static>(
    cx: &mut MountCx<'_>,
    node: NodeId,
    value_signal: Signal<String>,
    synced_text: Rc<RefCell<String>>,
    aria_label: Option<String>,
    initial_text: String,
    external_dirty: DirtyFlags,
    sync_fn: fn(&mut W, String),
) {
    cx.tree_mut().set_semantics(
        node,
        text_field_semantics(&aria_label, initial_text.clone()),
    );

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
            queue.update_widget(node, external_dirty, move |w| {
                if let Some(typed) = w.as_any_mut().and_then(|a| a.downcast_mut::<W>()) {
                    sync_fn(typed, next_for_widget);
                }
            });
        }
        if needs_semantics {
            queue.set_semantics(node, text_field_semantics(&aria_label, next));
        }
    });
}
