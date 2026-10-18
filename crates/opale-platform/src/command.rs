//! Commands emitted by the engine for the host shell to execute.

use std::time::Duration;

use kurbo::Rect;

use crate::{WindowDescriptor, WindowId};

/// A stable identifier for a host-managed timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimerId(u64);

impl TimerId {
    /// Create a timer identifier from a raw value.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// Return the underlying raw identifier value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Standard mouse cursor shapes that a host can display.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CursorIcon {
    /// The platform default arrow cursor.
    #[default]
    Default,
    /// A pointing hand, typically used for interactive links or buttons.
    Pointer,
    /// An I-beam cursor for selectable or editable text.
    Text,
    /// A precision crosshair cursor.
    Crosshair,
    /// An omnidirectional move cursor.
    Move,
    /// An open hand indicating draggable content.
    Grab,
    /// A closed hand indicating active dragging.
    Grabbing,
    /// An indicator that an action is not allowed.
    NotAllowed,
    /// A busy cursor indicating the application is waiting.
    Wait,
    /// A cursor indicating background progress while remaining interactive.
    Progress,
    /// Vertical resize cursor (north-south).
    ResizeNs,
    /// Horizontal resize cursor (east-west).
    ResizeEw,
    /// Diagonal resize cursor (northeast-southwest).
    ResizeNesw,
    /// Diagonal resize cursor (northwest-southeast).
    ResizeNwse,
}

/// A command produced by the headless engine for the platform host to execute.
///
/// Using commands instead of direct callbacks keeps the core engine pure and
/// headlessly testable across desktop, web, mobile, and test hosts.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum HostCommand {
    /// Request that the host schedule a redraw for `window`.
    RequestRedraw(WindowId),
    /// Update the active cursor icon for `window`.
    SetCursor {
        /// The target window.
        window: WindowId,
        /// The cursor icon to show.
        cursor: CursorIcon,
    },
    /// Update the title text of `window`.
    SetTitle {
        /// The target window.
        window: WindowId,
        /// The new title string.
        title: String,
    },
    /// Enable or disable input method editor (IME) composition for `window`.
    SetImeAllowed {
        /// The target window.
        window: WindowId,
        /// Whether IME composition should be accepted.
        allowed: bool,
    },
    /// Inform the OS IME where the active text caret or selection resides.
    SetImeArea {
        /// The target window.
        window: WindowId,
        /// The cursor or selection bounds in logical window coordinates.
        area: Rect,
    },
    /// Request that the host create a new window associated with `window`.
    OpenWindow {
        /// The identifier assigned to the new window.
        window: WindowId,
        /// Initial attributes for the new window.
        descriptor: WindowDescriptor,
    },
    /// Request that the host close `window`.
    CloseWindow(WindowId),
    /// Schedule a one-shot timer to fire after `after`.
    ScheduleTimer {
        /// The timer identifier returned when the timer fires.
        id: TimerId,
        /// Relative delay before the timer should fire.
        after: Duration,
    },
    /// Cancel a previously scheduled timer if it has not fired yet.
    CancelTimer(TimerId),
    /// Request that the host exit the application event loop.
    ExitApp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_id_preserves_raw_value() {
        assert_eq!(TimerId::new(9).get(), 9);
    }

    #[test]
    fn cursor_icon_defaults_to_default() {
        assert_eq!(CursorIcon::default(), CursorIcon::Default);
    }

    #[test]
    fn host_commands_support_equality_and_multi_window_ids() {
        let cmd_a = HostCommand::SetImeArea {
            window: WindowId::new(1),
            area: Rect::new(10.0, 20.0, 110.0, 44.0),
        };
        let cmd_b = HostCommand::SetImeArea {
            window: WindowId::new(1),
            area: Rect::new(10.0, 20.0, 110.0, 44.0),
        };
        let cmd_c = HostCommand::ScheduleTimer {
            id: TimerId::new(3),
            after: Duration::from_millis(16),
        };

        assert_eq!(cmd_a, cmd_b);
        assert_ne!(cmd_a, cmd_c);
    }
}
