//! Normalized input, IME, system theme, and lifecycle events.

use kurbo::Point;

use crate::{TimerId, Viewport, WindowId};

/// Whether a button or key was pressed or released.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElementState {
    /// The input became pressed.
    Pressed,
    /// The input became released.
    Released,
}

/// A stable identifier for a pointer stream (mouse, touch contact, or pen).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PointerId(u64);

impl PointerId {
    /// The default primary pointer (typically the main mouse cursor).
    pub const PRIMARY: Self = Self(0);

    /// Create a pointer identifier from a raw value.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// Return the underlying raw identifier value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl Default for PointerId {
    fn default() -> Self {
        Self::PRIMARY
    }
}

/// The hardware source of a pointer event.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerType {
    /// A mouse or trackpad cursor.
    #[default]
    Mouse,
    /// A direct touch contact.
    Touch,
    /// A stylus or pen input device.
    Pen,
}

/// A mouse or pointer button.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerButton {
    /// The primary (typically left) button.
    Left,
    /// The secondary (typically right) button.
    Right,
    /// The middle or wheel button.
    Middle,
    /// The navigation back button.
    Back,
    /// The navigation forward button.
    Forward,
    /// An extra platform-defined button code.
    Other(u16),
}

/// A scroll wheel or trackpad pan delta.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollDelta {
    /// Discrete line-based scroll increments.
    Lines {
        /// Horizontal lines.
        x: f64,
        /// Vertical lines.
        y: f64,
    },
    /// Smooth pixel-based scroll delta in logical pixels.
    Pixels {
        /// Horizontal logical pixels.
        x: f64,
        /// Vertical logical pixels.
        y: f64,
    },
}

/// Active keyboard modifier flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    /// Whether Shift is pressed.
    pub shift: bool,
    /// Whether Control is pressed.
    pub control: bool,
    /// Whether Alt (Option on macOS) is pressed.
    pub alt: bool,
    /// Whether Meta (Command on macOS, Super/Windows elsewhere) is pressed.
    pub meta: bool,
}

impl Modifiers {
    /// Whether no modifier keys are active.
    pub const fn is_empty(self) -> bool {
        !self.shift && !self.control && !self.alt && !self.meta
    }

    /// Whether the platform's primary shortcut modifier is pressed.
    ///
    /// Returns `meta` on macOS and `control` on Windows, Linux, and Web.
    pub const fn is_primary(self) -> bool {
        self.is_primary_for_macos(cfg!(target_os = "macos"))
    }

    /// Evaluate the primary shortcut modifier for an explicit macOS flag.
    pub const fn is_primary_for_macos(self, is_macos: bool) -> bool {
        if is_macos { self.meta } else { self.control }
    }
}

/// A logical keyboard key after layout translation.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LogicalKey {
    /// A printable character sequence produced by the key.
    Character(String),
    /// A well-known non-character key.
    Named(NamedKey),
    /// A key that the host could not identify.
    Unidentified,
}

/// A well-known logical key name.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NamedKey {
    /// Escape.
    Escape,
    /// Enter / Return.
    Enter,
    /// Tab.
    Tab,
    /// Backspace.
    Backspace,
    /// Delete.
    Delete,
    /// Space bar.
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
    /// Shift modifier.
    Shift,
    /// Control modifier.
    Control,
    /// Alt / Option modifier.
    Alt,
    /// Meta / Command / Super modifier.
    Meta,
}

/// A physical key position independent of the active keyboard layout.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhysicalKey {
    /// Physical `A` key.
    KeyA,
    /// Physical `B` key.
    KeyB,
    /// Physical `C` key.
    KeyC,
    /// Physical `D` key.
    KeyD,
    /// Physical `E` key.
    KeyE,
    /// Physical `F` key.
    KeyF,
    /// Physical `G` key.
    KeyG,
    /// Physical `H` key.
    KeyH,
    /// Physical `I` key.
    KeyI,
    /// Physical `J` key.
    KeyJ,
    /// Physical `K` key.
    KeyK,
    /// Physical `L` key.
    KeyL,
    /// Physical `M` key.
    KeyM,
    /// Physical `N` key.
    KeyN,
    /// Physical `O` key.
    KeyO,
    /// Physical `P` key.
    KeyP,
    /// Physical `Q` key.
    KeyQ,
    /// Physical `R` key.
    KeyR,
    /// Physical `S` key.
    KeyS,
    /// Physical `T` key.
    KeyT,
    /// Physical `U` key.
    KeyU,
    /// Physical `V` key.
    KeyV,
    /// Physical `W` key.
    KeyW,
    /// Physical `X` key.
    KeyX,
    /// Physical `Y` key.
    KeyY,
    /// Physical `Z` key.
    KeyZ,
    /// Physical `0` key.
    Digit0,
    /// Physical `1` key.
    Digit1,
    /// Physical `2` key.
    Digit2,
    /// Physical `3` key.
    Digit3,
    /// Physical `4` key.
    Digit4,
    /// Physical `5` key.
    Digit5,
    /// Physical `6` key.
    Digit6,
    /// Physical `7` key.
    Digit7,
    /// Physical `8` key.
    Digit8,
    /// Physical `9` key.
    Digit9,
    /// Physical Enter key.
    Enter,
    /// Physical Escape key.
    Escape,
    /// Physical Backspace key.
    Backspace,
    /// Physical Tab key.
    Tab,
    /// Physical Space key.
    Space,
    /// Physical Left arrow key.
    ArrowLeft,
    /// Physical Right arrow key.
    ArrowRight,
    /// Physical Up arrow key.
    ArrowUp,
    /// Physical Down arrow key.
    ArrowDown,
    /// A host-provided raw scancode that did not map to a known key.
    Unidentified(u32),
}

/// A normalized keyboard input event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// The layout-translated logical key.
    pub logical_key: LogicalKey,
    /// The layout-independent physical key.
    pub physical_key: PhysicalKey,
    /// Whether the key was pressed or released.
    pub state: ElementState,
    /// Whether this event came from OS key auto-repeat.
    pub repeat: bool,
    /// Active modifier keys at the time of the event.
    pub modifiers: Modifiers,
    /// Optional committed text produced by this key press.
    pub text: Option<String>,
}

/// An input method editor (IME) composition event.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeEvent {
    /// IME composition was enabled for the window.
    Enabled,
    /// Preedit composition text changed, with optional byte selection range.
    Preedit {
        /// The current preedit string.
        text: String,
        /// Optional UTF-8 byte range of the active caret/selection inside `text`.
        cursor: Option<(usize, usize)>,
    },
    /// The user committed final composed text.
    Commit(String),
    /// IME composition was disabled for the window.
    Disabled,
}

/// The operating system's preferred light or dark appearance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Appearance {
    /// Light mode.
    #[default]
    Light,
    /// Dark mode.
    Dark,
}

/// System-wide theme and accessibility preferences reported by the host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SystemTheme {
    /// Preferred light or dark appearance.
    pub appearance: Appearance,
    /// Optional OS accent color as sRGB RGBA8 bytes.
    pub accent_color: Option<[u8; 4]>,
    /// Whether the user prefers reduced motion animations.
    pub reduced_motion: bool,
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
    use crate::PhysicalSize;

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
