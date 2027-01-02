//! Shared editable text state machine (`TextEditState`) powering single-line
//! [`TextInput`](super::TextInput) and multi-line text editors with UTF-8 safe
//! selection, word/line navigation, pointer drag/multi-click selection, and IME preedit.

use std::ops::Range;
use std::time::{Duration, Instant};

use opale_scene::Point;
use opale_text::{TextLayout, TextPosition};

const MULTI_CLICK_TIMEOUT: Duration = Duration::from_millis(400);
const MULTI_CLICK_DISTANCE_SQ: f64 = 36.0; // 6px radius

/// Active IME composition preedit state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreeditState {
    pub(crate) text: String,
    pub(crate) cursor: Option<(usize, usize)>,
}

/// Outcome of a pointer-down gesture on editable text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PointerDownOutcome {
    /// Whether an active IME preedit was cancelled and cleared.
    pub(crate) cleared_preedit: bool,
    /// Whether caret or selection changed.
    pub(crate) selection_changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    Word,
    Punctuation,
}

fn classify_char(ch: char) -> CharClass {
    if ch.is_whitespace() {
        CharClass::Whitespace
    } else if ch.is_alphanumeric() || ch == '_' {
        CharClass::Word
    } else {
        CharClass::Punctuation
    }
}

/// Sanitize raw input for single-line (`multiline = false`) or multi-line (`multiline = true`).
pub(crate) fn sanitize_input(raw: &str, multiline: bool) -> String {
    if !multiline {
        raw.chars()
            .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
            .collect()
    } else {
        let mut out = String::with_capacity(raw.len());
        let mut chars = raw.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\0' => {}
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    out.push('\n');
                }
                other => out.push(other),
            }
        }
        out
    }
}

/// Clamp `idx` downward to a valid UTF-8 character boundary within `0..=s.len()`.
pub(crate) fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Step one UTF-8 scalar backward from `idx`.
pub(crate) fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let i = clamp_char_boundary(s, idx);
    if i == 0 {
        return 0;
    }
    s[..i].char_indices().next_back().map_or(0, |(pos, _)| pos)
}

/// Step one UTF-8 scalar forward from `idx`.
pub(crate) fn next_char_boundary(s: &str, idx: usize) -> usize {
    let i = clamp_char_boundary(s, idx);
    if i >= s.len() {
        return s.len();
    }
    let ch_len = s[i..].chars().next().map_or(0, char::len_utf8);
    i + ch_len
}

/// Find the previous word boundary before `idx` (skipping whitespace, then one contiguous class).
pub(crate) fn prev_word_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_char_boundary(s, idx);
    if i == 0 {
        return 0;
    }
    while i > 0 {
        let prev = prev_char_boundary(s, i);
        let ch = s[prev..i].chars().next().unwrap_or(' ');
        if classify_char(ch) != CharClass::Whitespace {
            break;
        }
        i = prev;
    }
    if i == 0 {
        return 0;
    }
    let first_prev = prev_char_boundary(s, i);
    let target_class = classify_char(s[first_prev..i].chars().next().unwrap_or(' '));
    i = first_prev;
    while i > 0 {
        let prev = prev_char_boundary(s, i);
        let ch = s[prev..i].chars().next().unwrap_or(' ');
        if classify_char(ch) != target_class {
            break;
        }
        i = prev;
    }
    i
}

/// Find the next word boundary after `idx` (skipping whitespace, then one contiguous class).
pub(crate) fn next_word_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_char_boundary(s, idx);
    let len = s.len();
    if i >= len {
        return len;
    }
    while i < len {
        let ch = s[i..].chars().next().unwrap_or(' ');
        if classify_char(ch) != CharClass::Whitespace {
            break;
        }
        i += ch.len_utf8();
    }
    if i >= len {
        return len;
    }
    let target_class = classify_char(s[i..].chars().next().unwrap_or(' '));
    while i < len {
        let ch = s[i..].chars().next().unwrap_or(' ');
        if classify_char(ch) != target_class {
            break;
        }
        i += ch.len_utf8();
    }
    i
}

/// Resolve the contiguous word/token range enclosing `idx` (for double-click selection).
pub(crate) fn word_range_at(s: &str, idx: usize) -> Range<usize> {
    if s.is_empty() {
        return 0..0;
    }
    let clamped = clamp_char_boundary(s, idx);
    let probe = if clamped < s.len() {
        clamped
    } else {
        prev_char_boundary(s, clamped)
    };
    let target_class = classify_char(s[probe..].chars().next().unwrap_or(' '));

    let mut start = probe;
    while start > 0 {
        let prev = prev_char_boundary(s, start);
        let ch = s[prev..start].chars().next().unwrap_or(' ');
        if classify_char(ch) != target_class {
            break;
        }
        start = prev;
    }
    let mut end = probe;
    while end < s.len() {
        let ch = s[end..].chars().next().unwrap_or(' ');
        if classify_char(ch) != target_class {
            break;
        }
        end += ch.len_utf8();
    }
    start..end
}

/// Pure editing, selection, navigation, and IME composition state shared across text editors.
#[derive(Debug)]
pub(crate) struct TextEditState {
    text: String,
    anchor: TextPosition,
    focus: TextPosition,
    preferred_x: Option<f64>,
    preedit: Option<PreeditState>,
    multiline: bool,
    pointer_selecting: bool,
    last_click: Option<(Instant, Point, u8)>,
}

impl TextEditState {
    pub(crate) fn single_line(initial: String) -> Self {
        let end = TextPosition::downstream(initial.len());
        Self {
            text: initial,
            anchor: end,
            focus: end,
            preferred_x: None,
            preedit: None,
            multiline: false,
            pointer_selecting: false,
            last_click: None,
        }
    }

    #[allow(dead_code)] // M5-4 TextArea 即将复用.
    pub(crate) fn multi_line(initial: String) -> Self {
        let mut state = Self::single_line(initial);
        state.multiline = true;
        state
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) const fn anchor(&self) -> TextPosition {
        self.anchor
    }

    pub(crate) const fn focus(&self) -> TextPosition {
        self.focus
    }

    pub(crate) fn selection_range(&self) -> Option<Range<usize>> {
        let start = clamp_char_boundary(&self.text, self.anchor.index.min(self.focus.index));
        let end = clamp_char_boundary(&self.text, self.anchor.index.max(self.focus.index));
        (start < end).then_some(start..end)
    }

    pub(crate) fn has_selection(&self) -> bool {
        self.selection_range().is_some()
    }

    #[allow(dead_code)] // M6 异步剪贴板 (Ctrl/Cmd+C/X) 直接复用.
    pub(crate) fn selected_text(&self) -> Option<&str> {
        self.selection_range().map(|r| &self.text[r])
    }

    pub(crate) fn has_active_preedit(&self) -> bool {
        self.preedit.as_ref().is_some_and(|p| !p.text.is_empty())
    }

    pub(crate) const fn is_pointer_selecting(&self) -> bool {
        self.pointer_selecting
    }

    /// Synchronize an external text update (e.g. from `Signal<String>`), preserving caret
    /// and selection when `next` matches the current buffer.
    pub(crate) fn sync_external(&mut self, next: String) -> bool {
        if self.text == next {
            return false;
        }
        self.text = next;
        let a = clamp_char_boundary(&self.text, self.anchor.index);
        let f = clamp_char_boundary(&self.text, self.focus.index);
        self.anchor = TextPosition::downstream(a);
        self.focus = TextPosition::downstream(f);
        self.preferred_x = None;
        self.preedit = None;
        self.pointer_selecting = false;
        true
    }

    /// Build the display string (with active IME preedit spliced over any selection),
    /// returning `(display_text, optional_preedit_byte_range, display_caret_position)`.
    pub(crate) fn composed_display(&self) -> (String, Option<Range<usize>>, TextPosition) {
        if let Some(preedit) = &self.preedit
            && !preedit.text.is_empty()
        {
            let (start, end) = match self.selection_range() {
                Some(r) => (r.start, r.end),
                None => {
                    let c = clamp_char_boundary(&self.text, self.focus.index);
                    (c, c)
                }
            };
            let mut composed =
                String::with_capacity(self.text.len() - (end - start) + preedit.text.len());
            composed.push_str(&self.text[..start]);
            composed.push_str(&preedit.text);
            composed.push_str(&self.text[end..]);

            let range = start..(start + preedit.text.len());
            let display_caret = match preedit.cursor {
                Some((_, cursor_end)) => start + clamp_char_boundary(&preedit.text, cursor_end),
                None => range.end,
            };
            (
                composed,
                Some(range),
                TextPosition::downstream(display_caret),
            )
        } else {
            let clamped = TextPosition::new(
                clamp_char_boundary(&self.text, self.focus.index),
                self.focus.affinity,
            );
            (self.text.clone(), None, clamped)
        }
    }

    /// Update active IME preedit state.
    pub(crate) fn set_preedit(&mut self, raw: &str, cursor: Option<(usize, usize)>) {
        let clean = sanitize_input(raw, self.multiline);
        if clean.is_empty() {
            self.preedit = None;
        } else {
            self.preedit = Some(PreeditState {
                text: clean,
                cursor,
            });
        }
    }

    /// Clear any active IME preedit, returning `true` if one existed.
    pub(crate) fn clear_preedit(&mut self) -> bool {
        self.preedit.take().is_some()
    }

    /// Replace the active selection (or insert at caret) with sanitized `raw`.
    ///
    /// Returns `true` if the buffer changed.
    pub(crate) fn replace_selection(&mut self, raw: &str) -> bool {
        let clean = sanitize_input(raw, self.multiline);
        let range = self.selection_range();
        if clean.is_empty() && range.is_none() {
            return false;
        }
        let (start, end) = match range {
            Some(r) => (r.start, r.end),
            None => {
                let c = clamp_char_boundary(&self.text, self.focus.index);
                (c, c)
            }
        };
        self.text.replace_range(start..end, &clean);
        let new_pos = TextPosition::downstream(start + clean.len());
        self.anchor = new_pos;
        self.focus = new_pos;
        self.preferred_x = None;
        true
    }

    /// Delete the active selection, or one char/word before the caret.
    pub(crate) fn delete_backward(&mut self, by_word: bool) -> bool {
        if let Some(range) = self.selection_range() {
            self.text.drain(range.clone());
            let pos = TextPosition::downstream(range.start);
            self.anchor = pos;
            self.focus = pos;
            self.preferred_x = None;
            return true;
        }
        let caret = clamp_char_boundary(&self.text, self.focus.index);
        if caret == 0 {
            return false;
        }
        let prev = if by_word {
            prev_word_boundary(&self.text, caret)
        } else {
            prev_char_boundary(&self.text, caret)
        };
        self.text.drain(prev..caret);
        let pos = TextPosition::downstream(prev);
        self.anchor = pos;
        self.focus = pos;
        self.preferred_x = None;
        true
    }

    /// Delete the active selection, or one char/word after the caret.
    pub(crate) fn delete_forward(&mut self, by_word: bool) -> bool {
        if let Some(range) = self.selection_range() {
            self.text.drain(range.clone());
            let pos = TextPosition::downstream(range.start);
            self.anchor = pos;
            self.focus = pos;
            self.preferred_x = None;
            return true;
        }
        let caret = clamp_char_boundary(&self.text, self.focus.index);
        if caret >= self.text.len() {
            return false;
        }
        let next = if by_word {
            next_word_boundary(&self.text, caret)
        } else {
            next_char_boundary(&self.text, caret)
        };
        self.text.drain(caret..next);
        let pos = TextPosition::downstream(caret);
        self.anchor = pos;
        self.focus = pos;
        self.preferred_x = None;
        true
    }

    fn set_positions(&mut self, anchor: TextPosition, focus: TextPosition) -> bool {
        let changed = self.anchor != anchor || self.focus != focus;
        self.anchor = anchor;
        self.focus = focus;
        changed
    }

    fn move_to(&mut self, next: TextPosition, extend: bool) -> bool {
        let clamped = TextPosition::new(clamp_char_boundary(&self.text, next.index), next.affinity);
        let anchor = if extend { self.anchor } else { clamped };
        self.set_positions(anchor, clamped)
    }

    /// Select the entire text buffer.
    pub(crate) fn select_all(&mut self) -> bool {
        self.preferred_x = None;
        self.set_positions(
            TextPosition::downstream(0),
            TextPosition::downstream(self.text.len()),
        )
    }

    /// Move caret left by one character or word, optionally extending the selection.
    pub(crate) fn move_left(&mut self, by_word: bool, extend: bool) -> bool {
        self.preferred_x = None;
        if !extend
            && !by_word
            && let Some(range) = self.selection_range()
        {
            return self.move_to(TextPosition::downstream(range.start), false);
        }
        let target = if by_word {
            prev_word_boundary(&self.text, self.focus.index)
        } else {
            prev_char_boundary(&self.text, self.focus.index)
        };
        self.move_to(TextPosition::downstream(target), extend)
    }

    /// Move caret right by one character or word, optionally extending the selection.
    pub(crate) fn move_right(&mut self, by_word: bool, extend: bool) -> bool {
        self.preferred_x = None;
        if !extend
            && !by_word
            && let Some(range) = self.selection_range()
        {
            return self.move_to(TextPosition::downstream(range.end), false);
        }
        let target = if by_word {
            next_word_boundary(&self.text, self.focus.index)
        } else {
            next_char_boundary(&self.text, self.focus.index)
        };
        self.move_to(TextPosition::downstream(target), extend)
    }

    /// Move caret to the start of the current visual line (or start of buffer when single-line).
    pub(crate) fn move_line_start(&mut self, layout: Option<&TextLayout>, extend: bool) -> bool {
        self.preferred_x = None;
        let next = if self.multiline
            && let Some(l) = layout
        {
            l.line_start(self.focus)
        } else {
            TextPosition::downstream(0)
        };
        self.move_to(next, extend)
    }

    /// Move caret to the end of the current visual line (or end of buffer when single-line).
    pub(crate) fn move_line_end(&mut self, layout: Option<&TextLayout>, extend: bool) -> bool {
        self.preferred_x = None;
        let next = if self.multiline
            && let Some(l) = layout
        {
            l.line_end(&self.text, self.focus)
        } else {
            TextPosition::downstream(self.text.len())
        };
        self.move_to(next, extend)
    }

    /// Move caret to the beginning of the document.
    #[allow(dead_code)] // M5-4 TextArea 复用.
    pub(crate) fn move_doc_start(&mut self, extend: bool) -> bool {
        self.preferred_x = None;
        self.move_to(TextPosition::downstream(0), extend)
    }

    /// Move caret to the end of the document.
    #[allow(dead_code)] // M5-4 TextArea 复用.
    pub(crate) fn move_doc_end(&mut self, extend: bool) -> bool {
        self.preferred_x = None;
        self.move_to(TextPosition::downstream(self.text.len()), extend)
    }

    /// Move caret vertically by `line_delta` visual lines while preserving horizontal column.
    #[allow(dead_code)] // M5-4 TextArea 复用.
    pub(crate) fn move_vertical(
        &mut self,
        layout: &TextLayout,
        line_delta: isize,
        extend: bool,
    ) -> bool {
        let target_x = *self
            .preferred_x
            .get_or_insert_with(|| layout.caret_rect_at(self.focus, 1.0).x0);
        let next = layout.move_vertical(self.focus, line_delta, target_x);
        self.move_to(next, extend)
    }

    /// Handle primary pointer-down in text-local coordinates (single/double/triple click + Shift).
    pub(crate) fn pointer_down(
        &mut self,
        layout: Option<&TextLayout>,
        text_pt: Point,
        shift: bool,
    ) -> PointerDownOutcome {
        let cleared_preedit = self.clear_preedit();
        self.preferred_x = None;

        let hit = if self.text.is_empty() {
            TextPosition::downstream(0)
        } else if let Some(l) = layout {
            let pos = l.hit_test_position(text_pt);
            TextPosition::new(clamp_char_boundary(&self.text, pos.index), pos.affinity)
        } else {
            TextPosition::downstream(0)
        };

        let now = Instant::now();
        let click_count = if shift {
            1
        } else if let Some((prev_time, prev_pt, prev_count)) = self.last_click
            && now.duration_since(prev_time) <= MULTI_CLICK_TIMEOUT
            && prev_pt.distance_squared(text_pt) <= MULTI_CLICK_DISTANCE_SQ
        {
            (prev_count % 3) + 1
        } else {
            1
        };
        self.last_click = Some((now, text_pt, click_count));

        let selection_changed = if shift {
            self.pointer_selecting = true;
            self.move_to(hit, true)
        } else {
            match click_count {
                2 => {
                    self.pointer_selecting = false;
                    let range = word_range_at(&self.text, hit.index);
                    self.set_positions(
                        TextPosition::downstream(range.start),
                        TextPosition::downstream(range.end),
                    )
                }
                3 => {
                    self.pointer_selecting = false;
                    if self.multiline
                        && let Some(l) = layout
                    {
                        let start = l.line_start(hit);
                        let end = l.line_end(&self.text, hit);
                        self.set_positions(start, end)
                    } else {
                        self.select_all()
                    }
                }
                _ => {
                    self.pointer_selecting = true;
                    self.move_to(hit, false)
                }
            }
        };

        PointerDownOutcome {
            cleared_preedit,
            selection_changed,
        }
    }

    /// Extend the active pointer drag selection to `text_pt`.
    pub(crate) fn pointer_drag(&mut self, layout: Option<&TextLayout>, text_pt: Point) -> bool {
        if !self.pointer_selecting || self.text.is_empty() {
            return false;
        }
        let Some(l) = layout else {
            return false;
        };
        let pos = l.hit_test_position(text_pt);
        let hit = TextPosition::new(clamp_char_boundary(&self.text, pos.index), pos.affinity);
        self.preferred_x = None;
        self.move_to(hit, true)
    }

    /// Finish any active pointer drag selection.
    pub(crate) fn pointer_up(&mut self) {
        self.pointer_selecting = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_boundaries_and_word_range_handle_ascii_punctuation_and_cjk() {
        let s = "hello  world_2! 你好";
        assert_eq!(next_word_boundary(s, 0), 5);
        assert_eq!(next_word_boundary(s, 5), 14);
        assert_eq!(next_word_boundary(s, 14), 15);
        assert_eq!(next_word_boundary(s, 15), s.len());

        assert_eq!(prev_word_boundary(s, s.len()), 16);
        assert_eq!(prev_word_boundary(s, 16), 14);
        assert_eq!(prev_word_boundary(s, 14), 7);
        assert_eq!(prev_word_boundary(s, 7), 0);

        assert_eq!(word_range_at(s, 8), 7..14);
        assert_eq!(word_range_at(s, 17), 16..s.len());
    }

    #[test]
    fn selection_replace_word_delete_and_collapse_behave_consistently() {
        let mut edit = TextEditState::single_line("alpha beta gamma".to_owned());
        assert!(edit.move_left(true, true)); // 选中 "gamma"
        assert_eq!(edit.selected_text(), Some("gamma"));

        // 非扩展左移收起到选区起点.
        assert!(edit.move_left(false, false));
        assert!(!edit.has_selection());
        assert_eq!(edit.focus().index, 11);

        // 全选后输入新字符直接替换全部文本.
        assert!(edit.select_all());
        assert_eq!(edit.selected_text(), Some("alpha beta gamma"));
        assert!(edit.replace_selection("ok\nline2"));
        assert_eq!(edit.text(), "okline2");
        assert!(!edit.has_selection());

        // Ctrl+Backspace 按词删除.
        assert!(edit.delete_backward(true));
        assert_eq!(edit.text(), "");
    }

    #[test]
    fn multi_line_sanitizes_crlf_and_preedit_replaces_active_selection_visually() {
        let mut edit = TextEditState::multi_line("ab\ncd".to_owned());
        assert!(edit.select_all());
        assert!(edit.replace_selection("hi\r\nthere"));
        assert_eq!(edit.text(), "hi\nthere");

        // 选中 "there" 后开启 IME preedit: 展示串用 preedit 覆盖选区, 提交后真正替换选区.
        assert!(edit.move_left(true, true));
        assert_eq!(edit.selected_text(), Some("there"));
        edit.set_preedit("ni", None);
        let (display, range, caret) = edit.composed_display();
        assert_eq!(display, "hi\nni");
        assert_eq!(range, Some(3..5));
        assert_eq!(caret.index, 5);
    }
}
