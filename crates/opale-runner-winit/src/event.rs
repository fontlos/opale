//! Conversion from winit events to normalized core events.
//!
//! This module only maps data; it does not touch the event loop or the window.
//! Keeping it separate makes the mapping testable without a native window.

use opale_core::{
    ElementState, Event, Key, Modifiers, NamedKey, PhysicalSize, Point, PointerButton, WheelDelta,
};
use winit::event::{ElementState as WinitElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey as WinitNamedKey};

// 把 winit 事件归一化成 core 事件; 返回 None 表示不需要交给引擎.
pub(crate) fn map_event(
    event: &WindowEvent,
    scale_factor: f64,
    modifiers: Modifiers,
) -> Option<Event> {
    match event {
        WindowEvent::Resized(size) => {
            Some(Event::Resized(PhysicalSize::new(size.width, size.height)))
        }
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => Some(Event::ScaleFactorChanged {
            scale_factor: *scale_factor,
        }),
        WindowEvent::CloseRequested => Some(Event::CloseRequested),
        WindowEvent::Focused(focused) => Some(Event::Focused(*focused)),
        WindowEvent::CursorMoved { position, .. } => {
            let position = position.to_logical::<f64>(scale_factor);
            Some(Event::CursorMoved {
                position: Point::new(position.x, position.y),
            })
        }
        WindowEvent::CursorLeft { .. } => Some(Event::CursorLeft),
        WindowEvent::MouseInput { state, button, .. } => Some(Event::MouseInput {
            state: map_state(*state),
            button: map_button(*button),
        }),
        WindowEvent::MouseWheel { delta, .. } => Some(Event::MouseWheel {
            delta: map_wheel(delta, scale_factor),
        }),
        WindowEvent::KeyboardInput { event, .. } => Some(Event::KeyboardInput {
            key: map_key(&event.logical_key),
            state: map_state(event.state),
            repeat: event.repeat,
            modifiers,
        }),
        WindowEvent::ModifiersChanged(modifiers) => {
            Some(Event::ModifiersChanged(map_modifiers(modifiers.state())))
        }
        _ => None,
    }
}

fn map_state(state: WinitElementState) -> ElementState {
    match state {
        WinitElementState::Pressed => ElementState::Pressed,
        WinitElementState::Released => ElementState::Released,
    }
}

fn map_button(button: MouseButton) -> PointerButton {
    match button {
        MouseButton::Left => PointerButton::Left,
        MouseButton::Right => PointerButton::Right,
        MouseButton::Middle => PointerButton::Middle,
        MouseButton::Back => PointerButton::Back,
        MouseButton::Forward => PointerButton::Forward,
        MouseButton::Other(button) => PointerButton::Other(button),
    }
}

fn map_wheel(delta: &MouseScrollDelta, scale_factor: f64) -> WheelDelta {
    match delta {
        MouseScrollDelta::LineDelta(x, y) => WheelDelta::Lines {
            x: f64::from(*x),
            y: f64::from(*y),
        },
        MouseScrollDelta::PixelDelta(position) => {
            let position = position.to_logical::<f64>(scale_factor);
            WheelDelta::Pixels {
                x: position.x,
                y: position.y,
            }
        }
    }
}

pub(crate) fn map_modifiers(state: ModifiersState) -> Modifiers {
    Modifiers {
        shift: state.shift_key(),
        control: state.control_key(),
        alt: state.alt_key(),
        meta: state.super_key(),
    }
}

fn map_key(key: &WinitKey) -> Key {
    match key {
        WinitKey::Character(text) => Key::Character(text.to_string()),
        WinitKey::Named(named) => map_named(*named).map_or(Key::Unidentified, Key::Named),
        _ => Key::Unidentified,
    }
}

fn map_named(named: WinitNamedKey) -> Option<NamedKey> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalSize as WinitPhysicalSize;

    #[test]
    fn maps_resize() {
        let event = WindowEvent::Resized(WinitPhysicalSize::new(320, 200));
        let mapped = map_event(&event, 1.0, Modifiers::default()).expect("resize event should map");
        assert_eq!(mapped, Event::Resized(PhysicalSize::new(320, 200)));
    }

    #[test]
    fn maps_close_and_redraw() {
        assert_eq!(
            map_event(&WindowEvent::CloseRequested, 1.0, Modifiers::default()),
            Some(Event::CloseRequested)
        );
        assert_eq!(
            map_event(&WindowEvent::RedrawRequested, 1.0, Modifiers::default()),
            None
        );
    }

    #[test]
    fn maps_named_and_character_keys() {
        assert_eq!(
            map_key(&WinitKey::Named(WinitNamedKey::Escape)),
            Key::Named(NamedKey::Escape)
        );
        assert_eq!(
            map_key(&WinitKey::Character("a".into())),
            Key::Character("a".to_owned())
        );
    }
}
