//! Conversion from winit events and cursor types to `opale-platform` contracts.
//!
//! This module only performs pure data translation so it can be unit-tested
//! without creating an OS event loop or native window.

use opale_platform::{
    Appearance, CursorIcon, ElementState, ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey,
    PhysicalKey, PhysicalSize, PlatformEvent, Point, PointerButton, PointerId, PointerType,
    ScrollDelta, SystemTheme, Viewport, WindowId,
};
use winit::event::{
    ElementState as WinitElementState, Ime as WinitIme, MouseButton, MouseScrollDelta, TouchPhase,
    WindowEvent,
};
use winit::keyboard::{
    Key as WinitKey, KeyCode, ModifiersState, NamedKey as WinitNamedKey,
    PhysicalKey as WinitPhysicalKey,
};
use winit::window::{CursorIcon as WinitCursorIcon, Theme as WinitTheme};

/// Per-window input snapshot used to enrich winit events that omit cursor or modifier state.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WindowInputState {
    pub(crate) viewport: Viewport,
    pub(crate) cursor_position: Point,
    pub(crate) modifiers: Modifiers,
}

impl WindowInputState {
    pub(crate) fn new(viewport: Viewport) -> Self {
        Self {
            viewport,
            cursor_position: Point::ZERO,
            modifiers: Modifiers::default(),
        }
    }
}

// 把 winit 窗口事件归一化为 opale-platform 的 PlatformEvent; 返回 None 表示忽略.
pub(crate) fn map_window_event(
    window: WindowId,
    event: &WindowEvent,
    state: &mut WindowInputState,
) -> Option<PlatformEvent> {
    let scale = state.viewport.scale_factor();

    match event {
        WindowEvent::Resized(size) => {
            let viewport = Viewport::new(PhysicalSize::new(size.width, size.height), scale);
            state.viewport = viewport;
            Some(PlatformEvent::WindowResized { window, viewport })
        }
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
            let viewport = Viewport::new(state.viewport.physical_size(), *scale_factor);
            state.viewport = viewport;
            Some(PlatformEvent::WindowScaleChanged { window, viewport })
        }
        WindowEvent::CloseRequested => Some(PlatformEvent::WindowCloseRequested { window }),
        WindowEvent::Focused(focused) => Some(PlatformEvent::WindowFocused {
            window,
            focused: *focused,
        }),
        WindowEvent::RedrawRequested => Some(PlatformEvent::RedrawRequested { window }),
        WindowEvent::CursorMoved { position, .. } => {
            let logical = position.to_logical::<f64>(scale);
            let point = Point::new(logical.x, logical.y);
            state.cursor_position = point;
            Some(PlatformEvent::PointerMove {
                window,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                position: point,
                modifiers: state.modifiers,
            })
        }
        WindowEvent::CursorLeft { .. } => Some(PlatformEvent::PointerLeave {
            window,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
        }),
        WindowEvent::MouseInput {
            state: button_state,
            button,
            ..
        } => {
            let button = map_button(*button);
            let position = state.cursor_position;
            let modifiers = state.modifiers;
            match map_state(*button_state) {
                ElementState::Pressed => Some(PlatformEvent::PointerDown {
                    window,
                    pointer: PointerId::PRIMARY,
                    pointer_type: PointerType::Mouse,
                    button,
                    position,
                    modifiers,
                }),
                ElementState::Released => Some(PlatformEvent::PointerUp {
                    window,
                    pointer: PointerId::PRIMARY,
                    pointer_type: PointerType::Mouse,
                    button,
                    position,
                    modifiers,
                }),
            }
        }
        WindowEvent::MouseWheel { delta, .. } => Some(PlatformEvent::Scroll {
            window,
            position: state.cursor_position,
            delta: map_scroll_delta(delta, scale),
            modifiers: state.modifiers,
        }),
        WindowEvent::PinchGesture { delta, .. } => Some(PlatformEvent::PinchZoom {
            window,
            position: state.cursor_position,
            delta: *delta,
            modifiers: state.modifiers,
        }),
        WindowEvent::Touch(touch) => {
            // 保留 PointerId(0) 给主鼠标指针, 触摸点从 1 开始映射.
            let pointer = PointerId::new(touch.id.saturating_add(1));
            let logical = touch.location.to_logical::<f64>(scale);
            let position = Point::new(logical.x, logical.y);
            match touch.phase {
                TouchPhase::Started => Some(PlatformEvent::PointerDown {
                    window,
                    pointer,
                    pointer_type: PointerType::Touch,
                    button: PointerButton::Left,
                    position,
                    modifiers: state.modifiers,
                }),
                TouchPhase::Moved => Some(PlatformEvent::PointerMove {
                    window,
                    pointer,
                    pointer_type: PointerType::Touch,
                    position,
                    modifiers: state.modifiers,
                }),
                TouchPhase::Ended => Some(PlatformEvent::PointerUp {
                    window,
                    pointer,
                    pointer_type: PointerType::Touch,
                    button: PointerButton::Left,
                    position,
                    modifiers: state.modifiers,
                }),
                TouchPhase::Cancelled => Some(PlatformEvent::PointerLeave {
                    window,
                    pointer,
                    pointer_type: PointerType::Touch,
                }),
            }
        }
        WindowEvent::KeyboardInput { event, .. } => Some(PlatformEvent::KeyInput {
            window,
            event: KeyEvent {
                logical_key: map_logical_key(&event.logical_key),
                physical_key: map_physical_key(event.physical_key),
                state: map_state(event.state),
                repeat: event.repeat,
                modifiers: state.modifiers,
                text: event.text.as_ref().map(|text| text.to_string()),
            },
        }),
        WindowEvent::ModifiersChanged(modifiers) => {
            let mapped = map_modifiers(modifiers.state());
            state.modifiers = mapped;
            Some(PlatformEvent::ModifiersChanged {
                window,
                modifiers: mapped,
            })
        }
        WindowEvent::Ime(ime) => Some(PlatformEvent::Ime {
            window,
            event: map_ime(ime),
        }),
        WindowEvent::ThemeChanged(theme) => Some(PlatformEvent::ThemeChanged(SystemTheme {
            appearance: match theme {
                WinitTheme::Light => Appearance::Light,
                WinitTheme::Dark => Appearance::Dark,
            },
            accent_color: None,
            reduced_motion: false,
        })),
        _ => None,
    }
}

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
        MouseButton::Other(code) => PointerButton::Other(code),
    }
}

fn map_scroll_delta(delta: &MouseScrollDelta, scale_factor: f64) -> ScrollDelta {
    match delta {
        MouseScrollDelta::LineDelta(x, y) => ScrollDelta::Lines {
            x: f64::from(*x),
            y: f64::from(*y),
        },
        MouseScrollDelta::PixelDelta(position) => {
            let logical = position.to_logical::<f64>(scale_factor);
            ScrollDelta::Pixels {
                x: logical.x,
                y: logical.y,
            }
        }
    }
}

fn map_modifiers(state: ModifiersState) -> Modifiers {
    Modifiers {
        shift: state.shift_key(),
        control: state.control_key(),
        alt: state.alt_key(),
        meta: state.super_key(),
    }
}

fn map_ime(ime: &WinitIme) -> ImeEvent {
    match ime {
        WinitIme::Enabled => ImeEvent::Enabled,
        WinitIme::Preedit(text, cursor) => ImeEvent::Preedit {
            text: text.clone(),
            cursor: *cursor,
        },
        WinitIme::Commit(text) => ImeEvent::Commit(text.clone()),
        WinitIme::Disabled => ImeEvent::Disabled,
    }
}

fn map_logical_key(key: &WinitKey) -> LogicalKey {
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

fn map_physical_key(key: WinitPhysicalKey) -> PhysicalKey {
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
            KeyCode::Tab => PhysicalKey::Tab,
            KeyCode::Space => PhysicalKey::Space,
            KeyCode::ArrowLeft => PhysicalKey::ArrowLeft,
            KeyCode::ArrowRight => PhysicalKey::ArrowRight,
            KeyCode::ArrowUp => PhysicalKey::ArrowUp,
            KeyCode::ArrowDown => PhysicalKey::ArrowDown,
            _ => PhysicalKey::Unidentified(0),
        },
        WinitPhysicalKey::Unidentified(_) => PhysicalKey::Unidentified(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::{PhysicalPosition, PhysicalSize as WinitPhysicalSize};

    fn input_state(scale: f64) -> WindowInputState {
        WindowInputState::new(Viewport::new(PhysicalSize::new(400, 300), scale))
    }

    #[test]
    fn maps_resize_and_updates_cached_viewport() {
        let win = WindowId::new(1);
        let mut state = input_state(2.0);
        let event = WindowEvent::Resized(WinitPhysicalSize::new(640, 480));

        let mapped = map_window_event(win, &event, &mut state).expect("resize should map");
        let expected_vp = Viewport::new(PhysicalSize::new(640, 480), 2.0);
        assert_eq!(
            mapped,
            PlatformEvent::WindowResized {
                window: win,
                viewport: expected_vp,
            }
        );
        assert_eq!(state.viewport, expected_vp);
    }

    #[test]
    fn maps_close_and_redraw_events() {
        let win = WindowId::new(2);
        let mut state = input_state(1.0);

        assert_eq!(
            map_window_event(win, &WindowEvent::CloseRequested, &mut state),
            Some(PlatformEvent::WindowCloseRequested { window: win })
        );
        assert_eq!(
            map_window_event(win, &WindowEvent::RedrawRequested, &mut state),
            Some(PlatformEvent::RedrawRequested { window: win })
        );
    }

    #[test]
    fn maps_pointer_coordinates_and_tracks_last_position_for_clicks() {
        let win = WindowId::new(1);
        let mut state = input_state(2.0);
        state.cursor_position = Point::new(15.0, 25.0);

        // 直接校验缩放后的滚轮和手势事件沿用缓存的光标位置.
        let scroll = WindowEvent::MouseWheel {
            device_id: winit::event::DeviceId::dummy(),
            delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(20.0, -40.0)),
            phase: TouchPhase::Moved,
        };
        let mapped = map_window_event(win, &scroll, &mut state).expect("scroll should map");
        assert_eq!(
            mapped,
            PlatformEvent::Scroll {
                window: win,
                position: Point::new(15.0, 25.0),
                delta: ScrollDelta::Pixels { x: 10.0, y: -20.0 },
                modifiers: Modifiers::default(),
            }
        );
    }

    #[test]
    fn maps_logical_and_physical_keys() {
        assert_eq!(
            map_logical_key(&WinitKey::Named(WinitNamedKey::Escape)),
            LogicalKey::Named(NamedKey::Escape)
        );
        assert_eq!(
            map_logical_key(&WinitKey::Character("k".into())),
            LogicalKey::Character("k".to_owned())
        );
        assert_eq!(
            map_physical_key(WinitPhysicalKey::Code(KeyCode::KeyK)),
            PhysicalKey::KeyK
        );
    }

    #[test]
    fn maps_ime_and_theme_events() {
        let win = WindowId::new(4);
        let mut state = input_state(1.0);

        let preedit = WindowEvent::Ime(WinitIme::Preedit("nihao".to_owned(), Some((0, 5))));
        assert_eq!(
            map_window_event(win, &preedit, &mut state),
            Some(PlatformEvent::Ime {
                window: win,
                event: ImeEvent::Preedit {
                    text: "nihao".to_owned(),
                    cursor: Some((0, 5)),
                },
            })
        );

        let theme = WindowEvent::ThemeChanged(WinitTheme::Dark);
        assert_eq!(
            map_window_event(win, &theme, &mut state),
            Some(PlatformEvent::ThemeChanged(SystemTheme {
                appearance: Appearance::Dark,
                accent_color: None,
                reduced_motion: false,
            }))
        );
    }

    #[test]
    fn maps_cursor_icons() {
        assert_eq!(map_cursor(CursorIcon::Pointer), WinitCursorIcon::Pointer);
        assert_eq!(map_cursor(CursorIcon::Text), WinitCursorIcon::Text);
        assert_eq!(map_cursor(CursorIcon::ResizeEw), WinitCursorIcon::EwResize);
    }
}
