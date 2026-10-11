//! Normalized input and lifecycle events.
//!
//! Positions are logical pixels; the runner converts platform coordinates before
//! creating these events. The enums are non-exhaustive so new input sources can be
//! added without breaking existing handlers.

// TODO(T6, 后续): 目前只覆盖常用输入; IME/触摸/拖放/raw device 按消费者需要再扩展.

use kurbo::Point;

use crate::PhysicalSize;

/// A normalized event delivered to the engine.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The window's physical size changed.
    Resized(PhysicalSize),
    /// The window's scale factor changed.
    ScaleFactorChanged {
        /// The new scale factor.
        scale_factor: f64,
    },
    /// The user asked to close the window.
    CloseRequested,
    /// The window gained or lost focus.
    Focused(bool),
    /// The pointer moved to a logical position.
    CursorMoved {
        /// The new pointer position in logical pixels.
        position: Point,
    },
    /// The pointer left the window.
    CursorLeft,
    /// A pointer button changed state.
    MouseInput {
        /// The new button state.
        state: ElementState,
        /// The button that changed.
        button: PointerButton,
    },
    /// The mouse wheel moved.
    MouseWheel {
        /// The scroll delta.
        delta: WheelDelta,
    },
    /// A keyboard key changed state.
    KeyboardInput {
        /// The logical key.
        key: Key,
        /// The new key state.
        state: ElementState,
        /// Whether this is an auto-repeat.
        repeat: bool,
        /// The modifiers active when the key changed.
        modifiers: Modifiers,
    },
    /// The active modifiers changed.
    ModifiersChanged(Modifiers),
}

/// Whether an input was pressed or released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementState {
    /// The input is now pressed.
    Pressed,
    /// The input is now released.
    Released,
}

/// A pointer button.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    /// The primary button.
    Left,
    /// The secondary button.
    Right,
    /// The middle button.
    Middle,
    /// The back button.
    Back,
    /// The forward button.
    Forward,
    /// A platform-provided extra button.
    Other(u16),
}

/// A scroll delta.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelDelta {
    /// A line-based delta.
    Lines {
        /// Horizontal lines.
        x: f64,
        /// Vertical lines.
        y: f64,
    },
    /// A pixel-based delta in logical pixels.
    Pixels {
        /// Horizontal pixels.
        x: f64,
        /// Vertical pixels.
        y: f64,
    },
}

/// A logical key.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// A printable character, possibly a multi-character sequence.
    Character(String),
    /// A named key such as an arrow or a modifier.
    Named(NamedKey),
    /// The platform did not identify the key.
    Unidentified,
}

/// A named key.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedKey {
    /// Escape.
    Escape,
    /// Enter.
    Enter,
    /// Tab.
    Tab,
    /// Backspace.
    Backspace,
    /// Delete.
    Delete,
    /// Space.
    Space,
    /// Left arrow.
    ArrowLeft,
    /// Right arrow.
    ArrowRight,
    /// Up arrow.
    ArrowUp,
    /// Down arrow.
    ArrowDown,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// Shift.
    Shift,
    /// Control.
    Control,
    /// Alt.
    Alt,
    /// Meta or Super.
    Meta,
}

/// The active keyboard modifiers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Whether Shift is active.
    pub shift: bool,
    /// Whether Control is active.
    pub control: bool,
    /// Whether Alt is active.
    pub alt: bool,
    /// Whether Meta or Super is active.
    pub meta: bool,
}

// TODO(T10, 0.6): 目前只有 handled/redraw; 事件路由、焦点、指针捕获需要更多响应字段.
/// How an event was handled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventResponse {
    handled: bool,
    redraw: bool,
}

impl EventResponse {
    /// The event was ignored.
    pub const fn ignored() -> Self {
        Self {
            handled: false,
            redraw: false,
        }
    }

    /// The event was handled and no redraw is needed.
    pub const fn handled() -> Self {
        Self {
            handled: true,
            redraw: false,
        }
    }

    /// The event was handled and a redraw is needed.
    pub const fn redraw() -> Self {
        Self {
            handled: true,
            redraw: true,
        }
    }

    /// Whether the event was handled.
    pub const fn is_handled(self) -> bool {
        self.handled
    }

    /// Whether a redraw was requested.
    pub const fn is_redraw_requested(self) -> bool {
        self.redraw
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_response_is_ignored() {
        let response = EventResponse::default();
        assert!(!response.is_handled());
        assert!(!response.is_redraw_requested());
    }

    #[test]
    fn redraw_response_is_handled() {
        let response = EventResponse::redraw();
        assert!(response.is_handled());
        assert!(response.is_redraw_requested());
    }

    #[test]
    fn event_types_are_comparable() {
        assert_eq!(Event::CloseRequested, Event::CloseRequested);
        assert_eq!(
            Event::ModifiersChanged(Modifiers {
                shift: true,
                ..Modifiers::default()
            }),
            Event::ModifiersChanged(Modifiers {
                shift: true,
                ..Modifiers::default()
            })
        );
    }
}
