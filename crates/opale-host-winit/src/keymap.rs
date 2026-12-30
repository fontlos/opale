//! Keyboard and cursor lookup tables translating `winit` enums into `opale-platform` contracts.

use opale_platform::command::CursorIcon;
use opale_platform::event::{LogicalKey, NamedKey, PhysicalKey};
use winit::keyboard::{
    Key as WinitKey, KeyCode, NamedKey as WinitNamedKey, NativeKeyCode,
    PhysicalKey as WinitPhysicalKey,
};
use winit::window::CursorIcon as WinitCursorIcon;

pub(crate) fn map_cursor(cursor: CursorIcon) -> WinitCursorIcon {
    match cursor {
        CursorIcon::Default => WinitCursorIcon::Default,
        CursorIcon::Pointer => WinitCursorIcon::Pointer,
        CursorIcon::Text => WinitCursorIcon::Text,
        CursorIcon::Crosshair => WinitCursorIcon::Crosshair,
        CursorIcon::Move => WinitCursorIcon::Move,
        CursorIcon::Grab => WinitCursorIcon::Grab,
        CursorIcon::Grabbing => WinitCursorIcon::Grabbing,
        CursorIcon::NotAllowed => WinitCursorIcon::NotAllowed,
        CursorIcon::Wait => WinitCursorIcon::Wait,
        CursorIcon::Progress => WinitCursorIcon::Progress,
        CursorIcon::ResizeNs => WinitCursorIcon::NsResize,
        CursorIcon::ResizeEw => WinitCursorIcon::EwResize,
        CursorIcon::ResizeNesw => WinitCursorIcon::NeswResize,
        CursorIcon::ResizeNwse => WinitCursorIcon::NwseResize,
        _ => WinitCursorIcon::Default,
    }
}

pub(crate) fn map_logical_key(key: &WinitKey) -> LogicalKey {
    match key {
        WinitKey::Character(text) => LogicalKey::Character(text.to_string()),
        WinitKey::Named(named) => {
            map_named_key(*named).map_or(LogicalKey::Unidentified, LogicalKey::Named)
        }
        _ => LogicalKey::Unidentified,
    }
}

fn map_named_key(named: WinitNamedKey) -> Option<NamedKey> {
    match named {
        WinitNamedKey::Escape => Some(NamedKey::Escape),
        WinitNamedKey::Enter => Some(NamedKey::Enter),
        WinitNamedKey::Tab => Some(NamedKey::Tab),
        WinitNamedKey::Backspace => Some(NamedKey::Backspace),
        WinitNamedKey::Delete => Some(NamedKey::Delete),
        WinitNamedKey::Space => Some(NamedKey::Space),
        WinitNamedKey::ArrowLeft => Some(NamedKey::ArrowLeft),
        WinitNamedKey::ArrowRight => Some(NamedKey::ArrowRight),
        WinitNamedKey::ArrowUp => Some(NamedKey::ArrowUp),
        WinitNamedKey::ArrowDown => Some(NamedKey::ArrowDown),
        WinitNamedKey::Home => Some(NamedKey::Home),
        WinitNamedKey::End => Some(NamedKey::End),
        WinitNamedKey::PageUp => Some(NamedKey::PageUp),
        WinitNamedKey::PageDown => Some(NamedKey::PageDown),
        WinitNamedKey::Shift => Some(NamedKey::Shift),
        WinitNamedKey::Control => Some(NamedKey::Control),
        WinitNamedKey::Alt => Some(NamedKey::Alt),
        WinitNamedKey::Meta | WinitNamedKey::Super => Some(NamedKey::Meta),
        _ => None,
    }
}

pub(crate) fn map_physical_key(key: WinitPhysicalKey) -> PhysicalKey {
    match key {
        WinitPhysicalKey::Code(code) => match code {
            KeyCode::KeyA => PhysicalKey::KeyA,
            KeyCode::KeyB => PhysicalKey::KeyB,
            KeyCode::KeyC => PhysicalKey::KeyC,
            KeyCode::KeyD => PhysicalKey::KeyD,
            KeyCode::KeyE => PhysicalKey::KeyE,
            KeyCode::KeyF => PhysicalKey::KeyF,
            KeyCode::KeyG => PhysicalKey::KeyG,
            KeyCode::KeyH => PhysicalKey::KeyH,
            KeyCode::KeyI => PhysicalKey::KeyI,
            KeyCode::KeyJ => PhysicalKey::KeyJ,
            KeyCode::KeyK => PhysicalKey::KeyK,
            KeyCode::KeyL => PhysicalKey::KeyL,
            KeyCode::KeyM => PhysicalKey::KeyM,
            KeyCode::KeyN => PhysicalKey::KeyN,
            KeyCode::KeyO => PhysicalKey::KeyO,
            KeyCode::KeyP => PhysicalKey::KeyP,
            KeyCode::KeyQ => PhysicalKey::KeyQ,
            KeyCode::KeyR => PhysicalKey::KeyR,
            KeyCode::KeyS => PhysicalKey::KeyS,
            KeyCode::KeyT => PhysicalKey::KeyT,
            KeyCode::KeyU => PhysicalKey::KeyU,
            KeyCode::KeyV => PhysicalKey::KeyV,
            KeyCode::KeyW => PhysicalKey::KeyW,
            KeyCode::KeyX => PhysicalKey::KeyX,
            KeyCode::KeyY => PhysicalKey::KeyY,
            KeyCode::KeyZ => PhysicalKey::KeyZ,
            KeyCode::Digit0 => PhysicalKey::Digit0,
            KeyCode::Digit1 => PhysicalKey::Digit1,
            KeyCode::Digit2 => PhysicalKey::Digit2,
            KeyCode::Digit3 => PhysicalKey::Digit3,
            KeyCode::Digit4 => PhysicalKey::Digit4,
            KeyCode::Digit5 => PhysicalKey::Digit5,
            KeyCode::Digit6 => PhysicalKey::Digit6,
            KeyCode::Digit7 => PhysicalKey::Digit7,
            KeyCode::Digit8 => PhysicalKey::Digit8,
            KeyCode::Digit9 => PhysicalKey::Digit9,
            KeyCode::Enter => PhysicalKey::Enter,
            KeyCode::Escape => PhysicalKey::Escape,
            KeyCode::Backspace => PhysicalKey::Backspace,
            KeyCode::Delete => PhysicalKey::Delete,
            KeyCode::Insert => PhysicalKey::Insert,
            KeyCode::Tab => PhysicalKey::Tab,
            KeyCode::Space => PhysicalKey::Space,
            KeyCode::ArrowLeft => PhysicalKey::ArrowLeft,
            KeyCode::ArrowRight => PhysicalKey::ArrowRight,
            KeyCode::ArrowUp => PhysicalKey::ArrowUp,
            KeyCode::ArrowDown => PhysicalKey::ArrowDown,
            KeyCode::Home => PhysicalKey::Home,
            KeyCode::End => PhysicalKey::End,
            KeyCode::PageUp => PhysicalKey::PageUp,
            KeyCode::PageDown => PhysicalKey::PageDown,
            KeyCode::ShiftLeft => PhysicalKey::ShiftLeft,
            KeyCode::ShiftRight => PhysicalKey::ShiftRight,
            KeyCode::ControlLeft => PhysicalKey::ControlLeft,
            KeyCode::ControlRight => PhysicalKey::ControlRight,
            KeyCode::AltLeft => PhysicalKey::AltLeft,
            KeyCode::AltRight => PhysicalKey::AltRight,
            KeyCode::SuperLeft => PhysicalKey::MetaLeft,
            KeyCode::SuperRight => PhysicalKey::MetaRight,
            KeyCode::CapsLock => PhysicalKey::CapsLock,
            KeyCode::Minus => PhysicalKey::Minus,
            KeyCode::Equal => PhysicalKey::Equal,
            KeyCode::BracketLeft => PhysicalKey::BracketLeft,
            KeyCode::BracketRight => PhysicalKey::BracketRight,
            KeyCode::Backslash => PhysicalKey::Backslash,
            KeyCode::Semicolon => PhysicalKey::Semicolon,
            KeyCode::Quote => PhysicalKey::Quote,
            KeyCode::Backquote => PhysicalKey::Backquote,
            KeyCode::Comma => PhysicalKey::Comma,
            KeyCode::Period => PhysicalKey::Period,
            KeyCode::Slash => PhysicalKey::Slash,
            KeyCode::F1 => PhysicalKey::F1,
            KeyCode::F2 => PhysicalKey::F2,
            KeyCode::F3 => PhysicalKey::F3,
            KeyCode::F4 => PhysicalKey::F4,
            KeyCode::F5 => PhysicalKey::F5,
            KeyCode::F6 => PhysicalKey::F6,
            KeyCode::F7 => PhysicalKey::F7,
            KeyCode::F8 => PhysicalKey::F8,
            KeyCode::F9 => PhysicalKey::F9,
            KeyCode::F10 => PhysicalKey::F10,
            KeyCode::F11 => PhysicalKey::F11,
            KeyCode::F12 => PhysicalKey::F12,
            _ => PhysicalKey::Unidentified(0),
        },
        WinitPhysicalKey::Unidentified(native) => {
            let code = match native {
                NativeKeyCode::Windows(c) => u32::from(c),
                NativeKeyCode::MacOS(c) => u32::from(c),
                NativeKeyCode::Xkb(c) | NativeKeyCode::Android(c) => c,
                NativeKeyCode::Unidentified => 0,
            };
            PhysicalKey::Unidentified(code)
        }
    }
}
