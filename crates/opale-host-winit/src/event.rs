//! Conversion from winit window events to `opale-platform` contracts.
//!
//! This module only performs pure data translation so it can be unit-tested
//! without creating an OS event loop or native window.

use opale_platform::event::{
    Appearance, ElementState, ImeEvent, KeyEvent, Modifiers, PointerButton, PointerId, PointerType,
    ScrollDelta, SystemTheme,
};
use opale_platform::window::PhysicalSize;
use opale_platform::{PlatformEvent, Point, Viewport, WindowId};
use winit::event::{
    ElementState as WinitElementState, Ime as WinitIme, MouseButton, MouseScrollDelta, TouchPhase,
    WindowEvent,
};
use winit::keyboard::ModifiersState;
use winit::window::Theme as WinitTheme;

use crate::keymap::{map_logical_key, map_physical_key};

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
        WindowEvent::ThemeChanged(theme) => Some(PlatformEvent::ThemeChanged(map_theme(*theme))),
        _ => None,
    }
}

pub(crate) fn map_theme(theme: WinitTheme) -> SystemTheme {
    SystemTheme {
        appearance: match theme {
            WinitTheme::Light => Appearance::Light,
            WinitTheme::Dark => Appearance::Dark,
        },
        accent_color: None,
        reduced_motion: false,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::map_cursor;
    use opale_platform::command::CursorIcon;
    use opale_platform::event::{LogicalKey, NamedKey, PhysicalKey};
    use winit::dpi::{PhysicalPosition, PhysicalSize as WinitPhysicalSize};
    use winit::keyboard::{
        Key as WinitKey, KeyCode, NamedKey as WinitNamedKey, PhysicalKey as WinitPhysicalKey,
    };
    use winit::window::CursorIcon as WinitCursorIcon;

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

        // 1. CursorMoved 按 2x DPI 缩放为逻辑坐标 (15, 25) 并缓存在 state.cursor_position.
        let moved = WindowEvent::CursorMoved {
            device_id: winit::event::DeviceId::dummy(),
            position: PhysicalPosition::new(30.0, 50.0),
        };
        assert_eq!(
            map_window_event(win, &moved, &mut state),
            Some(PlatformEvent::PointerMove {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                position: Point::new(15.0, 25.0),
                modifiers: Modifiers::default(),
            })
        );
        assert_eq!(state.cursor_position, Point::new(15.0, 25.0));

        // 2. MouseInput 按下/抬起复用最新缓存逻辑坐标 (15, 25).
        let press = WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            state: WinitElementState::Pressed,
            button: MouseButton::Left,
        };
        assert_eq!(
            map_window_event(win, &press, &mut state),
            Some(PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(15.0, 25.0),
                modifiers: Modifiers::default(),
            })
        );

        let release = WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            state: WinitElementState::Released,
            button: MouseButton::Left,
        };
        assert_eq!(
            map_window_event(win, &release, &mut state),
            Some(PlatformEvent::PointerUp {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(15.0, 25.0),
                modifiers: Modifiers::default(),
            })
        );

        // 3. MouseWheel 按缩放因子归一化像素增量并沿用缓存坐标.
        let scroll = WindowEvent::MouseWheel {
            device_id: winit::event::DeviceId::dummy(),
            delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(20.0, -40.0)),
            phase: TouchPhase::Moved,
        };
        assert_eq!(
            map_window_event(win, &scroll, &mut state),
            Some(PlatformEvent::Scroll {
                window: win,
                position: Point::new(15.0, 25.0),
                delta: ScrollDelta::Pixels { x: 10.0, y: -20.0 },
                modifiers: Modifiers::default(),
            })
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
