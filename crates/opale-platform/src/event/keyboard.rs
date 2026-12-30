//! Keyboard modifier flags, key enums, key events, and IME payloads.

use super::ElementState;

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
    pub(crate) const fn is_primary_for_macos(self, is_macos: bool) -> bool {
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
    /// Physical Delete key.
    Delete,
    /// Physical Insert key.
    Insert,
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
    /// Physical Home key.
    Home,
    /// Physical End key.
    End,
    /// Physical PageUp key.
    PageUp,
    /// Physical PageDown key.
    PageDown,
    /// Physical Left Shift key.
    ShiftLeft,
    /// Physical Right Shift key.
    ShiftRight,
    /// Physical Left Control key.
    ControlLeft,
    /// Physical Right Control key.
    ControlRight,
    /// Physical Left Alt / Option key.
    AltLeft,
    /// Physical Right Alt / Option key.
    AltRight,
    /// Physical Left Meta / Command / Super key.
    MetaLeft,
    /// Physical Right Meta / Command / Super key.
    MetaRight,
    /// Physical CapsLock key.
    CapsLock,
    /// Physical Minus (`-`) key.
    Minus,
    /// Physical Equal (`=`) key.
    Equal,
    /// Physical Left Bracket (`[`) key.
    BracketLeft,
    /// Physical Right Bracket (`]`) key.
    BracketRight,
    /// Physical Backslash (`\`) key.
    Backslash,
    /// Physical Semicolon (`;`) key.
    Semicolon,
    /// Physical Quote (`'`) key.
    Quote,
    /// Physical Backquote (`` ` ``) key.
    Backquote,
    /// Physical Comma (`,`) key.
    Comma,
    /// Physical Period (`.`) key.
    Period,
    /// Physical Slash (`/`) key.
    Slash,
    /// Physical F1 key.
    F1,
    /// Physical F2 key.
    F2,
    /// Physical F3 key.
    F3,
    /// Physical F4 key.
    F4,
    /// Physical F5 key.
    F5,
    /// Physical F6 key.
    F6,
    /// Physical F7 key.
    F7,
    /// Physical F8 key.
    F8,
    /// Physical F9 key.
    F9,
    /// Physical F10 key.
    F10,
    /// Physical F11 key.
    F11,
    /// Physical F12 key.
    F12,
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
