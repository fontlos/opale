//! Normalized input, IME, system theme, and lifecycle events.

mod keyboard;
mod pointer;
mod theme;

use kurbo::Point;

use crate::command::TimerId;
use crate::{Viewport, WindowId};

pub use keyboard::{ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey, PhysicalKey};
pub use pointer::{PointerButton, PointerId, PointerType, ScrollDelta};
pub use theme::{Appearance, SystemTheme};

/// Whether a button or key was pressed or released.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElementState {
    /// The input became pressed.
    Pressed,
    /// The input became released.
    Released,
}

/// A normalized event delivered from a platform host into the headless engine.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEvent {
    /// The application entered an active foreground state (important on mobile/web).
    Resumed,
    /// The application was suspended and render surfaces should be released.
    Suspended,
    /// A host window was created with an initial viewport.
    WindowCreated {
        /// The newly created window identifier.
        window: WindowId,
        /// The initial viewport of the window.
        viewport: Viewport,
    },
    /// A window's drawable viewport changed size.
    WindowResized {
        /// The resized window.
        window: WindowId,
        /// The updated viewport.
        viewport: Viewport,
    },
    /// A window's DPI scale factor changed.
    WindowScaleChanged {
        /// The affected window.
        window: WindowId,
        /// The updated viewport reflecting the new scale factor.
        viewport: Viewport,
    },
    /// A window gained or lost OS focus.
    WindowFocused {
        /// The affected window.
        window: WindowId,
        /// Whether the window is now focused.
        focused: bool,
    },
    /// The user requested to close the window (e.g. clicking the close button).
    WindowCloseRequested {
        /// The window requested to close.
        window: WindowId,
    },
    /// The host closed and destroyed the window.
    WindowClosed {
        /// The closed window.
        window: WindowId,
    },
    /// The host requests that the window render and present a frame.
    RedrawRequested {
        /// The window that should redraw.
        window: WindowId,
    },
    /// A pointer moved within the window.
    PointerMove {
        /// The target window.
        window: WindowId,
        /// The pointer stream identifier.
        pointer: PointerId,
        /// The pointer device category.
        pointer_type: PointerType,
        /// Pointer coordinates in logical pixels.
        position: Point,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// A pointer button or touch contact became pressed.
    PointerDown {
        /// The target window.
        window: WindowId,
        /// The pointer stream identifier.
        pointer: PointerId,
        /// The pointer device category.
        pointer_type: PointerType,
        /// The pressed button.
        button: PointerButton,
        /// Pointer coordinates in logical pixels.
        position: Point,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// A pointer button or touch contact became released.
    PointerUp {
        /// The target window.
        window: WindowId,
        /// The pointer stream identifier.
        pointer: PointerId,
        /// The pointer device category.
        pointer_type: PointerType,
        /// The released button.
        button: PointerButton,
        /// Pointer coordinates in logical pixels.
        position: Point,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// A pointer left the window bounds.
    PointerLeave {
        /// The target window.
        window: WindowId,
        /// The pointer stream identifier.
        pointer: PointerId,
        /// The pointer device category.
        pointer_type: PointerType,
    },
    /// A scroll wheel or trackpad pan occurred.
    Scroll {
        /// The target window.
        window: WindowId,
        /// Pointer position at the time of scrolling, in logical pixels.
        position: Point,
        /// The scroll delta.
        delta: ScrollDelta,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// A pinch-to-zoom gesture delta occurred.
    PinchZoom {
        /// The target window.
        window: WindowId,
        /// Focal position in logical pixels.
        position: Point,
        /// Relative magnification delta.
        delta: f64,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// A keyboard key changed state.
    KeyInput {
        /// The target window.
        window: WindowId,
        /// Normalized keyboard payload.
        event: KeyEvent,
    },
    /// The active modifier keys changed for a window.
    ModifiersChanged {
        /// The target window.
        window: WindowId,
        /// Updated modifier flags.
        modifiers: Modifiers,
    },
    /// An IME composition event arrived for a window.
    Ime {
        /// The target window.
        window: WindowId,
        /// Normalized IME payload.
        event: ImeEvent,
    },
    /// System theme or reduced-motion preferences changed.
    ThemeChanged(SystemTheme),
    /// The event loop was woken up via [`WakeHandle`](crate::WakeHandle).
    Wake,
    /// A host-scheduled timer expired.
    TimerFired(TimerId),
}

impl PlatformEvent {
    /// Return the window associated with this event, if it is window-scoped.
    pub const fn window_id(&self) -> Option<WindowId> {
        match self {
            Self::WindowCreated { window, .. }
            | Self::WindowResized { window, .. }
            | Self::WindowScaleChanged { window, .. }
            | Self::WindowFocused { window, .. }
            | Self::WindowCloseRequested { window }
            | Self::WindowClosed { window }
            | Self::RedrawRequested { window }
            | Self::PointerMove { window, .. }
            | Self::PointerDown { window, .. }
            | Self::PointerUp { window, .. }
            | Self::PointerLeave { window, .. }
            | Self::Scroll { window, .. }
            | Self::PinchZoom { window, .. }
            | Self::KeyInput { window, .. }
            | Self::ModifiersChanged { window, .. }
            | Self::Ime { window, .. } => Some(*window),
            Self::Resumed
            | Self::Suspended
            | Self::ThemeChanged(_)
            | Self::Wake
            | Self::TimerFired(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::PhysicalSize;

    #[test]
    fn modifiers_primary_switches_between_macos_and_other_platforms() {
        let ctrl = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        let meta = Modifiers {
            meta: true,
            ..Modifiers::default()
        };

        assert!(Modifiers::default().is_empty());
        assert!(!ctrl.is_empty());
        assert!(ctrl.is_primary_for_macos(false));
        assert!(!ctrl.is_primary_for_macos(true));
        assert!(meta.is_primary_for_macos(true));
        assert!(!meta.is_primary_for_macos(false));
    }

    #[test]
    fn platform_event_reports_window_id_only_for_window_events() {
        let win = WindowId::new(3);
        let resize = PlatformEvent::WindowResized {
            window: win,
            viewport: Viewport::new(PhysicalSize::new(800, 600), 1.0),
        };
        let ime = PlatformEvent::Ime {
            window: win,
            event: ImeEvent::Commit("你好".to_owned()),
        };

        assert_eq!(resize.window_id(), Some(win));
        assert_eq!(ime.window_id(), Some(win));
        assert_eq!(PlatformEvent::Wake.window_id(), None);
        assert_eq!(PlatformEvent::Resumed.window_id(), None);
        assert_eq!(PlatformEvent::TimerFired(TimerId::new(1)).window_id(), None);
    }

    #[test]
    fn key_and_pointer_events_carry_expected_payloads() {
        let key_event = KeyEvent {
            logical_key: LogicalKey::Character("c".to_owned()),
            physical_key: PhysicalKey::KeyC,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers {
                control: true,
                ..Modifiers::default()
            },
            text: Some("c".to_owned()),
        };
        let event = PlatformEvent::KeyInput {
            window: WindowId::new(1),
            event: key_event.clone(),
        };

        assert_eq!(
            event,
            PlatformEvent::KeyInput {
                window: WindowId::new(1),
                event: key_event,
            }
        );
        assert_eq!(PointerId::default(), PointerId::PRIMARY);
        assert_eq!(PointerType::default(), PointerType::Mouse);
        assert_eq!(SystemTheme::default().appearance, Appearance::Light);
    }
}
