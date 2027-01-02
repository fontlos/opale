//! Retained `UiTree` event routing, focus traversal, hover synthesis, and pointer capture tests.

use std::cell::RefCell;
use std::rc::Rc;

use kurbo::Point;
use opale_core::tree::{DirtyFlags, UiTree};
use opale_core::widget::{Flex, Stack, Visibility};
use opale_platform::command::CursorIcon;
use opale_platform::event::{
    ElementState, ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey, PhysicalKey, PointerButton,
    PointerId, PointerType,
};
use opale_platform::{HostCommand, PlatformEvent};

use integration_tests::{Recorder, viewport, win};

#[test]
// 验证 Capture -> Target -> Bubble 三阶段路由与 stop_propagation 截断.
fn three_phase_dispatch_and_stop() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Recorder::new("root", Rc::clone(&log)));
    let mid = tree
        .add_child(
            tree.root_id(),
            Recorder::new("mid", Rc::clone(&log)).stop_on_bubble(),
        )
        .expect("root exists");
    let _leaf = tree
        .add_child(
            mid,
            Recorder::new("leaf", Rc::clone(&log)).with_size(50.0, 50.0),
        )
        .expect("mid exists");

    let vp = viewport(100, 100);
    tree.layout(vp);

    let mut commands = Vec::new();
    let down = PlatformEvent::PointerDown {
        window: win(),
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(10.0, 10.0),
        modifiers: Modifiers::default(),
    };
    let handled = tree.dispatch_event(win(), vp, &down, &mut commands);

    assert!(handled);
    // root:bub:down 因 mid 在冒泡期 stop_propagation 被阻断.
    assert_eq!(
        *log.borrow(),
        vec![
            "root:cap:down",
            "mid:cap:down",
            "leaf:tgt:down",
            "mid:bub:down"
        ]
    );
}

#[test]
// 验证 PointerEnter/Leave 合成与指针捕获下的路由与释放.
fn hover_synthesis_and_capture() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let left = tree
        .add_child(
            tree.root_id(),
            Recorder::new("left", Rc::clone(&log))
                .with_size(40.0, 40.0)
                .capture_on_down(),
        )
        .expect("root exists");
    let _right = tree
        .add_child(
            tree.root_id(),
            Recorder::new("right", Rc::clone(&log)).with_size(40.0, 40.0),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    // 移入 left -> 合成 left:enter.
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(10.0, 10.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert!(log.borrow().contains(&"left:enter".to_owned()));

    // 按下 left 并捕获指针 -> 产生 SetCursor 与 RequestRedraw 命令.
    log.borrow_mut().clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerDown {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(10.0, 10.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), Some(left));
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Grabbing,
    }));
    assert!(commands.contains(&HostCommand::RequestRedraw(win())));

    // 拖拽到窗口远端 (90, 90) 仍路由到被捕获的 left.
    log.borrow_mut().clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(90.0, 90.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(*log.borrow(), vec!["left:tgt:move(90,90)"]);

    // 抬起指针后自动释放捕获.
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerUp {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(90.0, 90.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), None);
}

#[test]
// 验证 Tab 焦点遍历与 IME 事件向当前焦点节点定向投递.
fn tab_focus_and_ime_delivery() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let first = tree
        .add_child(
            tree.root_id(),
            Recorder::new("first", Rc::clone(&log))
                .with_size(40.0, 20.0)
                .focusable(),
        )
        .expect("root exists");
    let second = tree
        .add_child(
            tree.root_id(),
            Recorder::new("second", Rc::clone(&log))
                .with_size(40.0, 20.0)
                .focusable(),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    let tab_press = PlatformEvent::KeyInput {
        window: win(),
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Tab),
            physical_key: PhysicalKey::Tab,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };

    assert!(tree.dispatch_event(win(), vp, &tab_press, &mut commands));
    assert_eq!(tree.focused(), Some(first));

    assert!(tree.dispatch_event(win(), vp, &tab_press, &mut commands));
    assert_eq!(tree.focused(), Some(second));

    // IME 提交定向送到当前焦点 second.
    let ime = PlatformEvent::Ime {
        window: win(),
        event: ImeEvent::Commit("测试".to_owned()),
    };
    assert!(tree.dispatch_event(win(), vp, &ime, &mut commands));

    assert_eq!(
        *log.borrow(),
        vec![
            "first:focus_in",
            "first:focus_out",
            "second:focus_in",
            "second:ime:测试",
        ]
    );
}

#[test]
// 验证点击焦点子树外部自动清除焦点并派发 FocusOut.
fn click_outside_clears_focus() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let input = tree
        .add_child(
            tree.root_id(),
            Recorder::new("input", Rc::clone(&log))
                .with_size(40.0, 20.0)
                .focusable(),
        )
        .expect("root exists");
    let _other = tree
        .add_child(
            tree.root_id(),
            Recorder::new("other", Rc::clone(&log)).with_size(40.0, 20.0),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    tree.set_focus(win(), &vp, Some(input), &mut commands);
    assert_eq!(tree.focused(), Some(input));

    // 点击焦点节点自身保持焦点不变.
    let down_inside = PlatformEvent::PointerDown {
        window: win(),
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(10.0, 10.0),
        modifiers: Modifiers::default(),
    };
    tree.dispatch_event(win(), vp, &down_inside, &mut commands);
    assert_eq!(tree.focused(), Some(input));

    // 点击非可聚焦兄弟节点 -> 自动触发 FocusOut 并清空焦点.
    let down_outside = PlatformEvent::PointerDown {
        window: win(),
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(60.0, 10.0),
        modifiers: Modifiers::default(),
    };
    tree.dispatch_event(win(), vp, &down_outside, &mut commands);
    assert_eq!(tree.focused(), None);
    assert!(log.borrow().contains(&"input:focus_out".to_owned()));
}

#[test]
// 验证隐藏当前焦点节点后自动失焦并阻断后续键盘/IME 事件.
fn hide_focused_node_blurs() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Stack::new());
    let vis = tree
        .add_child(tree.root_id(), Visibility::new(true))
        .expect("root exists");
    let input = tree
        .add_child(
            vis,
            Recorder::new("input", Rc::clone(&log))
                .with_size(80.0, 30.0)
                .focusable(),
        )
        .expect("vis exists");

    let vp = viewport(100, 100);
    tree.layout(vp);

    let mut commands = Vec::new();
    tree.set_focus(win(), &vp, Some(input), &mut commands);
    assert_eq!(tree.focused(), Some(input));

    // 通过 Patch 隐藏祖先 Visibility -> focused() 立刻返回 None.
    let mut queue = opale_core::PatchQueue::new();
    queue.update_widget(vis, DirtyFlags::PAINT, |w| {
        if let Some(v) = w.as_any_mut().and_then(|a| a.downcast_mut::<Visibility>()) {
            v.set_visible(false);
        }
    });
    tree.apply_patches(&mut queue);
    assert_eq!(tree.focused(), None);

    // 紧接着到达的 IME 事件应先向隐藏节点合成 FocusOut, 且不再向其投递 IME.
    log.borrow_mut().clear();
    let ime = PlatformEvent::Ime {
        window: win(),
        event: ImeEvent::Commit("secret".to_owned()),
    };
    let handled = tree.dispatch_event(win(), vp, &ime, &mut commands);
    assert!(!handled);
    assert_eq!(*log.borrow(), vec!["input:focus_out"]);

    // 尝试对隐藏节点 set_focus 应被拒绝.
    tree.set_focus(win(), &vp, Some(input), &mut commands);
    assert_eq!(tree.focused(), None);
}

#[test]
// 验证沿 hovered_path 自底向上解析嵌套控件光标并在离开子节点后恢复父光标.
fn nested_cursor_resolution() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree =
        UiTree::new(Recorder::new("outer", Rc::clone(&log)).with_cursor(CursorIcon::Pointer));
    let _inner = tree
        .add_child(
            tree.root_id(),
            Recorder::new("inner", Rc::clone(&log))
                .with_size(40.0, 40.0)
                .with_cursor(CursorIcon::Text),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    // 移入嵌套子元素 -> 应解析为最内层 Text 光标.
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(10.0, 10.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.active_cursor(), CursorIcon::Text);
    assert_eq!(
        commands,
        vec![HostCommand::SetCursor {
            window: win(),
            cursor: CursorIcon::Text,
        }]
    );

    // 移出子元素但仍停留在父元素上 -> 恢复父元素 Pointer 光标, 不回退到 Default.
    commands.clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(60.0, 60.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.active_cursor(), CursorIcon::Pointer);
    assert_eq!(
        commands,
        vec![HostCommand::SetCursor {
            window: win(),
            cursor: CursorIcon::Pointer,
        }]
    );

    // 在父元素内部继续移动不重复发送 SetCursor.
    commands.clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(70.0, 70.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert!(commands.is_empty());

    // 指针离开窗口 -> 恢复 Default 光标.
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerLeave {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
        },
        &mut commands,
    );
    assert_eq!(tree.active_cursor(), CursorIcon::Default);
    assert_eq!(
        commands,
        vec![HostCommand::SetCursor {
            window: win(),
            cursor: CursorIcon::Default,
        }]
    );
}

#[test]
// 验证拖出捕获后松开鼠标能立即刷新悬停路径并重置光标.
fn pointer_up_refreshes_hover_and_cursor() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Stack::new());
    let btn = tree
        .add_child(
            tree.root_id(),
            Recorder::new("btn", Rc::clone(&log))
                .with_size(40.0, 40.0)
                .with_cursor(CursorIcon::Pointer)
                .capture_on_down(),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    // 悬停并按下捕获.
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(10.0, 10.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.active_cursor(), CursorIcon::Pointer);

    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerDown {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(10.0, 10.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), Some(btn));
    assert_eq!(tree.active_cursor(), CursorIcon::Grabbing);

    // 拖到按钮区域外并松开 -> 释放捕获, 合成 PointerLeave 并恢复 Default 光标.
    log.borrow_mut().clear();
    commands.clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerUp {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(80.0, 80.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), None);
    assert!(tree.hovered_path().is_empty());
    assert!(log.borrow().contains(&"btn:leave".to_owned()));
    assert_eq!(tree.active_cursor(), CursorIcon::Default);
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Default,
    }));
}

#[test]
// 验证 Engine::apply_patches 补丁落地后立即对账禁用/移除节点的焦点, 悬停与光标.
fn patches_reconcile_interaction() {
    use opale_core::Engine;
    use opale_core::widget::Disabled;

    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Stack::new());
    let dis = tree
        .add_child(tree.root_id(), Disabled::new(false))
        .expect("root exists");
    let btn = tree
        .add_child(
            dis,
            Recorder::new("btn", Rc::clone(&log))
                .with_size(60.0, 40.0)
                .focusable()
                .with_cursor(CursorIcon::Pointer),
        )
        .expect("dis exists");

    let vp = viewport(100, 100);
    let mut engine = Engine::new();
    engine.add_window(win(), tree, vp);
    let _ = engine.prepare_frame(win());

    let mut commands = Vec::new();
    engine.handle_event(
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(20.0, 20.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    engine
        .tree_mut(win())
        .expect("window exists")
        .set_focus(win(), &vp, Some(btn), &mut commands);
    assert_eq!(
        engine.tree(win()).expect("window exists").active_cursor(),
        CursorIcon::Pointer
    );

    // 仅通过 Patch 禁用祖先 Disabled: 无需等待下一次输入事件即刻发出 FocusOut/PointerLeave/SetCursor(Default).
    log.borrow_mut().clear();
    commands.clear();
    let mut queue = opale_core::PatchQueue::new();
    queue.update_widget(dis, DirtyFlags::PAINT | DirtyFlags::A11Y, |w| {
        if let Some(d) = w.as_any_mut().and_then(|a| a.downcast_mut::<Disabled>()) {
            d.set_disabled(true);
        }
    });
    engine.apply_patches(win(), &mut queue, &mut commands);

    let t = engine.tree(win()).expect("window exists");
    assert_eq!(t.focused(), None);
    assert!(!t.hovered_path().contains(&btn));
    assert_eq!(t.active_cursor(), CursorIcon::Default);
    assert!(log.borrow().contains(&"btn:focus_out".to_owned()));
    assert!(log.borrow().contains(&"btn:leave".to_owned()));
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Default,
    }));

    // 再次启用并悬停后直接移除子树 -> 光标立即恢复 Default.
    queue.update_widget(dis, DirtyFlags::PAINT | DirtyFlags::A11Y, |w| {
        if let Some(d) = w.as_any_mut().and_then(|a| a.downcast_mut::<Disabled>()) {
            d.set_disabled(false);
        }
    });
    engine.apply_patches(win(), &mut queue, &mut commands);
    commands.clear();
    engine.handle_event(
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(20.0, 20.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(
        engine.tree(win()).expect("window exists").active_cursor(),
        CursorIcon::Pointer
    );

    commands.clear();
    queue.mutate_tree(move |t| {
        t.remove_subtree(dis);
    });
    engine.apply_patches(win(), &mut queue, &mut commands);
    assert_eq!(
        engine.tree(win()).expect("window exists").active_cursor(),
        CursorIcon::Default
    );
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Default,
    }));
}

#[test]
// 验证窗口失焦清空全部指针捕获并通知被捕获节点重置按压态.
fn window_blur_clears_captures() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Stack::new());
    let btn = tree
        .add_child(
            tree.root_id(),
            Recorder::new("btn", Rc::clone(&log))
                .with_size(40.0, 40.0)
                .capture_on_down(),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerDown {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(10.0, 10.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), Some(btn));
    assert_eq!(tree.active_cursor(), CursorIcon::Grabbing);

    // 窗口失焦时即使按钮不可聚焦, 也应释放捕获, 通知失焦并恢复默认光标.
    log.borrow_mut().clear();
    commands.clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::WindowFocused {
            window: win(),
            focused: false,
        },
        &mut commands,
    );
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), None);
    assert!(log.borrow().contains(&"btn:win_blur".to_owned()));
    assert_eq!(tree.active_cursor(), CursorIcon::Default);
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Default,
    }));
}

#[test]
// 验证 Shift+Tab 逆序循环切换焦点.
fn shift_tab_reverse_focus() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let first = tree
        .add_child(
            tree.root_id(),
            Recorder::new("first", Rc::clone(&log))
                .with_size(30.0, 20.0)
                .focusable(),
        )
        .expect("root exists");
    let second = tree
        .add_child(
            tree.root_id(),
            Recorder::new("second", Rc::clone(&log))
                .with_size(30.0, 20.0)
                .focusable(),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();
    let shift_tab = PlatformEvent::KeyInput {
        window: win(),
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Tab),
            physical_key: PhysicalKey::Tab,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
            text: None,
        },
    };

    // 无焦点时按 Shift+Tab 应回绕聚焦最后一个可聚焦节点, 再按一次回到第一个.
    assert!(tree.dispatch_event(win(), vp, &shift_tab, &mut commands));
    assert_eq!(tree.focused(), Some(second));
    assert!(tree.dispatch_event(win(), vp, &shift_tab, &mut commands));
    assert_eq!(tree.focused(), Some(first));
    assert!(tree.dispatch_event(win(), vp, &shift_tab, &mut commands));
    assert_eq!(tree.focused(), Some(second));
}

#[test]
// 验证滚轮与捏合缩放事件路由至命中目标并向上冒泡.
fn scroll_and_pinch_bubble() {
    use opale_platform::event::ScrollDelta;

    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Recorder::new("root", Rc::clone(&log)));
    let _leaf = tree
        .add_child(
            tree.root_id(),
            Recorder::new("leaf", Rc::clone(&log)).with_size(40.0, 40.0),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::Scroll {
            window: win(),
            position: Point::new(10.0, 10.0),
            delta: ScrollDelta::Pixels { x: 0.0, y: -16.0 },
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PinchZoom {
            window: win(),
            position: Point::new(10.0, 10.0),
            delta: 0.25,
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );

    assert_eq!(
        *log.borrow(),
        vec![
            "root:cap:scroll",
            "leaf:tgt:scroll",
            "root:bub:scroll",
            "root:cap:pinch",
            "leaf:tgt:pinch",
            "root:bub:pinch",
        ]
    );
}
