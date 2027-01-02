//! Interactive built-in control tests (`Button`, `ScrollView`, `Checkbox`, `Switch`, `Slider`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use opale_core::PatchQueue;
use opale_core::a11y::Role;
use opale_core::tree::DirtyFlags;
use opale_platform::event::{
    ElementState, KeyEvent, LogicalKey, Modifiers, NamedKey, PhysicalKey, PointerButton, PointerId,
    PointerType,
};
use opale_platform::window::PhysicalSize;
use opale_platform::{HostCommand, PlatformEvent, Point, Viewport, WindowId};
use opale_reactive::{ReactiveRuntime, create_signal};
use opale_scene::color::Color;
use opale_text::FontFamily;
use opale_view::mount::{
    drain_patches_until_quiescent, mount_root_view, mount_root_view_with_text,
};
use opale_view::*;

use integration_tests::{build_deterministic_text_system, collect_leaf_draw_ops, vp};

#[test]
// 验证按钮键盘 Enter/Space 激活与聚焦环绘制.
fn button_keyboard_and_focus_ring() {
    use opale_platform::event::KeyEvent;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let clicks = Rc::new(Cell::new(0_usize));
    let clicks_cb = Rc::clone(&clicks);

    let mut tree = mount_root_view(&rt, &patches, move || {
        button(container().size(20.0, 12.0))
            .primary()
            .size(100.0, 40.0)
            .on_click(move || clicks_cb.set(clicks_cb.get() + 1))
    });

    let win = WindowId::new(1);
    tree.layout(vp());
    let mut commands = Vec::new();

    // Tab 聚焦按钮 -> 独立 ButtonWidget 直接在事件处理内标 PAINT 脏 (零 reactive 补丁, 零布局脏).
    let tab = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Tab),
            physical_key: PhysicalKey::Tab,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &tab, &mut commands));
    assert!(patches.borrow().is_empty());
    let focused_id = tree.focused().expect("button should receive focus");
    let dirty = tree.dirty_flags(focused_id).expect("focused button exists");
    assert!(dirty.contains(DirtyFlags::PAINT));
    assert!(!dirty.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));
    assert!(commands.contains(&HostCommand::RequestRedraw(win)));

    // 按 Enter 立即触发 on_click.
    let enter = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Enter),
            physical_key: PhysicalKey::Enter,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &enter, &mut commands));
    assert_eq!(clicks.get(), 1);

    // 按下 Space 不立即触发, 松开 Space 才触发 on_click.
    let space_down = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Space),
            physical_key: PhysicalKey::Space,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };
    let space_up = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Space),
            physical_key: PhysicalKey::Space,
            state: ElementState::Released,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &space_down, &mut commands));
    assert_eq!(clicks.get(), 1);
    rt.batch(|| tree.dispatch_event(win, vp(), &space_up, &mut commands));
    assert_eq!(clicks.get(), 2);
}

#[test]
// 验证 Primary 按钮高对比度焦点环与禁用态弱化表面配色.
fn button_primary_focus_and_disabled_style() {
    use opale_platform::event::KeyEvent;
    use opale_scene::{Brush, DrawOp, Scene};

    use opale_view::theme::Theme;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut disabled = rt.enter(|| create_signal(false));

    let mut tree = mount_root_view(&rt, &patches, move || {
        button(container().size(20.0, 12.0))
            .primary()
            .size(100.0, 40.0)
            .disabled(disabled)
    });

    let win = WindowId::new(1);
    tree.layout(vp());
    let mut commands = Vec::new();
    let dark = Theme::dark();

    // 1. Tab 聚焦 Primary 按钮 -> 焦点环必须使用与 primary 填充高对比度的 on_primary 色.
    let tab = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Tab),
            physical_key: PhysicalKey::Tab,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &tab, &mut commands));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);

    let mut scene = Scene::new();
    tree.paint(&mut scene);
    let mut ops = Vec::new();
    collect_leaf_draw_ops(scene.ops(), &mut ops);
    let ring_color = ops.iter().find_map(|op| match op {
        DrawOp::StrokeRoundedRect {
            brush: Brush::Solid(c),
            ..
        } => Some(*c),
        _ => None,
    });
    assert_eq!(ring_color, Some(dark.colors.on_primary.with_alpha(0.85)));
    assert_ne!(ring_color, Some(dark.colors.primary));

    // 2. 禁用 Primary 按钮 -> 填充回落到中性弱化表面并带柔和边框, 保证 text_disabled 可读性.
    rt.batch(|| disabled.set(true));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);

    let mut disabled_scene = Scene::new();
    tree.paint(&mut disabled_scene);
    let mut disabled_ops = Vec::new();
    collect_leaf_draw_ops(disabled_scene.ops(), &mut disabled_ops);
    let fill_color = disabled_ops.iter().find_map(|op| match op {
        DrawOp::FillRoundedRect {
            brush: Brush::Solid(c),
            ..
        } => Some(*c),
        _ => None,
    });
    let border_color = disabled_ops.iter().find_map(|op| match op {
        DrawOp::StrokeRoundedRect {
            brush: Brush::Solid(c),
            ..
        } => Some(*c),
        _ => None,
    });
    assert_eq!(
        fill_color,
        Some(dark.colors.surface_elevated.with_alpha(0.55))
    );
    assert_eq!(border_color, Some(dark.colors.border));
}

#[test]
// 验证按钮拖出取消点击, 忽略键盘重复触发及前景色向下透传.
fn button_drag_cancel_and_foreground() {
    use opale_scene::{Brush, DrawOp, Scene};

    use opale_view::theme::Theme;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();
    let clicks = Rc::new(Cell::new(0_usize));
    let clicks_cb = Rc::clone(&clicks);
    let mut disabled = rt.enter(|| create_signal(false));

    let mut tree = mount_root_view_with_text(&rt, &patches, &text_system, move || {
        container()
            .align(opale_core::layout::Alignment::TOP_LEFT)
            .child(
                button(
                    label("Save")
                        .family(FontFamily::named("OpaleTest"))
                        .font_size(14.0),
                )
                .primary()
                .size(100.0, 40.0)
                .on_click(move || clicks_cb.set(clicks_cb.get() + 1))
                .disabled(disabled),
            )
    });

    let win = WindowId::new(1);
    tree.layout(vp());
    let mut commands = Vec::new();

    // 1. Primary 按钮内部未显式着色的 Label 应自动继承 on_primary 前景色.
    let mut scene = Scene::new();
    tree.paint(&mut scene);
    let mut ops = Vec::new();
    collect_leaf_draw_ops(scene.ops(), &mut ops);
    let glyph_color = ops.iter().find_map(|op| match op {
        DrawOp::DrawGlyphRun {
            brush: Brush::Solid(c),
            ..
        } => Some(*c),
        _ => None,
    });
    assert_eq!(glyph_color, Some(Theme::dark().colors.on_primary));

    // 2. 按钮内按下后拖出外部松开 -> 不触发 on_click, 但按钮仍获得了焦点.
    let down_inside = PlatformEvent::PointerDown {
        window: win,
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(20.0, 20.0),
        modifiers: Modifiers::default(),
    };
    let up_outside = PlatformEvent::PointerUp {
        window: win,
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(180.0, 80.0),
        modifiers: Modifiers::default(),
    };
    rt.batch(|| {
        tree.dispatch_event(win, vp(), &down_inside, &mut commands);
        tree.dispatch_event(win, vp(), &up_outside, &mut commands);
    });
    assert_eq!(clicks.get(), 0);
    assert!(tree.focused().is_some());

    // 3. 长按重复触发的 Enter / Space (repeat = true) 不得重复触发 on_click.
    for (logical, physical) in [
        (LogicalKey::Named(NamedKey::Enter), PhysicalKey::Enter),
        (LogicalKey::Named(NamedKey::Space), PhysicalKey::Space),
    ] {
        let repeat_key = PlatformEvent::KeyInput {
            window: win,
            event: KeyEvent {
                logical_key: logical,
                physical_key: physical,
                state: ElementState::Pressed,
                repeat: true,
                modifiers: Modifiers::default(),
                text: None,
            },
        };
        rt.batch(|| tree.dispatch_event(win, vp(), &repeat_key, &mut commands));
    }
    assert_eq!(clicks.get(), 0);

    // 4. 禁用后子 Label 前景色切换为 text_disabled.
    rt.batch(|| disabled.set(true));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    let mut disabled_scene = Scene::new();
    tree.paint(&mut disabled_scene);
    let mut disabled_ops = Vec::new();
    collect_leaf_draw_ops(disabled_scene.ops(), &mut disabled_ops);
    let disabled_glyph_color = disabled_ops.iter().find_map(|op| match op {
        DrawOp::DrawGlyphRun {
            brush: Brush::Solid(c),
            ..
        } => Some(*c),
        _ => None,
    });
    assert_eq!(
        disabled_glyph_color,
        Some(Theme::dark().colors.text_disabled)
    );
}

#[test]
// 验证 ScrollView 滚轮夹紧, 偏移后命中同步与覆盖式滚动条拖拽拦截.
fn scroll_view_wheel_and_scrollbar_drag() {
    use opale_platform::event::ScrollDelta;
    use opale_scene::Vec2;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let last_scroll = Rc::new(Cell::new(Vec2::ZERO));

    let c1 = Rc::clone(&clicked);
    let c2 = Rc::clone(&clicked);
    let c3 = Rc::clone(&clicked);
    let s_obs = Rc::clone(&last_scroll);

    // 视口高 100px, 内容高 300px (3 个 100px 按钮), max_scroll_y = 200px.
    let mut tree = mount_root_view(&rt, &patches, move || {
        scroll_view(
            column()
                .stretch()
                .child(
                    container()
                        .height(100.0)
                        .background(Color::from_rgb8(200, 0, 0))
                        .on_click(move || c1.borrow_mut().push(1)),
                )
                .child(
                    container()
                        .height(100.0)
                        .background(Color::from_rgb8(0, 200, 0))
                        .on_click(move || c2.borrow_mut().push(2)),
                )
                .child(
                    container()
                        .height(100.0)
                        .background(Color::from_rgb8(0, 0, 200))
                        .on_click(move || c3.borrow_mut().push(3)),
                ),
        )
        .size(120.0, 100.0)
        .aria_label("Items")
        .on_scroll(move |offset| s_obs.set(offset))
    });

    let v = Viewport::new(PhysicalSize::new(120, 100), 1.0);
    tree.layout(v);
    let win = WindowId::new(1);
    let mut commands = Vec::new();

    // 1. 初始点击 y=50 命中第 1 项.
    let click = |t: &mut opale_core::UiTree, x: f64, y: f64, cmds: &mut Vec<HostCommand>| {
        t.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(x, y),
                modifiers: Modifiers::default(),
            },
            cmds,
        );
        t.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerUp {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(x, y),
                modifiers: Modifiers::default(),
            },
            cmds,
        );
    };
    click(&mut tree, 40.0, 50.0, &mut commands);
    assert_eq!(*clicked.borrow(), vec![1]);

    // 2. 滚轮向下滚 100px (Pixels y = -100): 偏移到 100px, 点击 y=50 转为命中第 2 项.
    assert!(tree.dispatch_event(
        win,
        v,
        &PlatformEvent::Scroll {
            window: win,
            position: Point::new(40.0, 50.0),
            delta: ScrollDelta::Pixels { x: 0.0, y: -100.0 },
            modifiers: Modifiers::default(),
        },
        &mut commands,
    ));
    assert_eq!(last_scroll.get(), Vec2::new(0.0, 100.0));
    click(&mut tree, 40.0, 50.0, &mut commands);
    assert_eq!(*clicked.borrow(), vec![1, 2]);

    // 3. 在覆盖式滚动条轨道底部 (x=114, y=90) 点击并拖拽到底部: Capture 拦截, 不误触下方按钮, 偏移滚到底部 200px.
    let before_clicks = clicked.borrow().len();
    tree.dispatch_event(
        win,
        v,
        &PlatformEvent::PointerDown {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(114.0, 90.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    tree.dispatch_event(
        win,
        v,
        &PlatformEvent::PointerMove {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(114.0, 98.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    tree.dispatch_event(
        win,
        v,
        &PlatformEvent::PointerUp {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(114.0, 98.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(clicked.borrow().len(), before_clicks);
    assert!((last_scroll.get().y - 200.0).abs() < 1e-3);

    // 此时点击 y=50 命中第 3 项.
    click(&mut tree, 40.0, 50.0, &mut commands);
    assert_eq!(*clicked.borrow(), vec![1, 2, 3]);
}

#[test]
// 验证嵌套 ScrollView 边界滚轮冒泡与水平 Shift 滚轮映射.
fn nested_scroll_bubble_and_shift_x() {
    use opale_platform::event::ScrollDelta;
    use opale_scene::Vec2;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let outer_y = Rc::new(Cell::new(0.0_f64));
    let inner_y = Rc::new(Cell::new(0.0_f64));
    let horiz_x = Rc::new(Cell::new(0.0_f64));

    let oy = Rc::clone(&outer_y);
    let iy = Rc::clone(&inner_y);

    // 嵌套垂直 ScrollView: 内层 max_scroll_y = 60, 外层 max_scroll_y = 100.
    let mut tree = mount_root_view(&rt, &patches, move || {
        scroll_view(
            column()
                .child(
                    scroll_view(container().size(100.0, 120.0))
                        .size(100.0, 60.0)
                        .on_scroll(move |v: Vec2| iy.set(v.y)),
                )
                .child(container().size(100.0, 140.0)),
        )
        .size(100.0, 100.0)
        .on_scroll(move |v: Vec2| oy.set(v.y))
    });

    let v = Viewport::new(PhysicalSize::new(100, 100), 1.0);
    tree.layout(v);
    let win = WindowId::new(1);
    let mut commands = Vec::new();

    // 第一次在内层向下滚 60px -> 仅内层滚到底, 外层不动.
    tree.dispatch_event(
        win,
        v,
        &PlatformEvent::Scroll {
            window: win,
            position: Point::new(20.0, 20.0),
            delta: ScrollDelta::Pixels { x: 0.0, y: -60.0 },
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(inner_y.get(), 60.0);
    assert_eq!(outer_y.get(), 0.0);

    // 内层已触底, 再向下滚 40px -> 自动冒泡由外层消费.
    tree.dispatch_event(
        win,
        v,
        &PlatformEvent::Scroll {
            window: win,
            position: Point::new(20.0, 20.0),
            delta: ScrollDelta::Pixels { x: 0.0, y: -40.0 },
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(inner_y.get(), 60.0);
    assert_eq!(outer_y.get(), 40.0);

    // 水平 ScrollView 支持 Shift + 垂直滚轮映射到 X 轴.
    let hx = Rc::clone(&horiz_x);
    let mut htree = mount_root_view(&rt, &patches, move || {
        scroll_view(container().size(260.0, 40.0))
            .horizontal()
            .size(100.0, 40.0)
            .on_scroll(move |v: Vec2| hx.set(v.x))
    });
    let hv = Viewport::new(PhysicalSize::new(100, 40), 1.0);
    htree.layout(hv);
    htree.dispatch_event(
        win,
        hv,
        &PlatformEvent::Scroll {
            window: win,
            position: Point::new(20.0, 20.0),
            delta: ScrollDelta::Lines { x: 0.0, y: -2.0 },
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        },
        &mut commands,
    );
    assert_eq!(horiz_x.get(), 80.0);
}

#[test]
// 验证 Checkbox 与 Switch 的点击, 键盘切换, 外部信号同步, 语义与禁用态.
fn checkbox_and_switch_interaction() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut cb_sig = rt.enter(|| create_signal(false));
    let mut sw_sig = rt.enter(|| create_signal(false));
    let cb_log = Rc::new(RefCell::new(Vec::new()));
    let sw_log = Rc::new(RefCell::new(Vec::new()));
    let cb_log_c = Rc::clone(&cb_log);
    let sw_log_c = Rc::clone(&sw_log);
    let mut is_disabled = rt.enter(|| create_signal(false));

    let mut tree = mount_root_view(&rt, &patches, move || {
        column()
            .gap(10.0)
            .child(
                checkbox(cb_sig)
                    .aria_label("Agree")
                    .on_change(move |v| cb_log_c.borrow_mut().push(v))
                    .disabled(is_disabled),
            )
            .child(
                switch(sw_sig)
                    .aria_label("Dark mode")
                    .on_change(move |v| sw_log_c.borrow_mut().push(v)),
            )
    });

    let v = Viewport::new(PhysicalSize::new(200, 120), 1.0);
    tree.layout(v);
    let win = WindowId::new(1);
    let mut commands = Vec::new();

    let col_id = tree.children(tree.root_id()).expect("root")[0];
    let disabled_wrap = tree.children(col_id).expect("col")[0];
    let cb_id = tree.children(disabled_wrap).expect("disabled")[0];
    let sw_id = tree.children(col_id).expect("col")[1];

    // 校验初始无障碍语义 Role 与 value.
    let cb_sem = tree.effective_semantics(cb_id).expect("cb sem");
    assert_eq!(cb_sem.role, Role::Checkbox);
    assert_eq!(cb_sem.value.as_deref(), Some("false"));
    assert_eq!(cb_sem.label.as_deref(), Some("Agree"));
    let sw_sem = tree.effective_semantics(sw_id).expect("sw sem");
    assert_eq!(sw_sem.role, Role::Switch);
    assert_eq!(sw_sem.value.as_deref(), Some("false"));

    let cb_center = tree.rect(cb_id).expect("cb rect").center();
    let sw_center = tree.rect(sw_id).expect("sw rect").center();

    // 1. 点击 Checkbox 切换为 true, 并聚焦.
    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: cb_center,
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerUp {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: cb_center,
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
    });
    assert!(rt.enter(|| cb_sig.get_untracked()));
    assert_eq!(*cb_log.borrow(), vec![true]);
    let _ = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(
        tree.effective_semantics(cb_id)
            .expect("cb")
            .value
            .as_deref(),
        Some("true")
    );

    // 2. 聚焦状态下按 Space (按下+松开) 切回 false.
    let space_down = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Space),
            physical_key: PhysicalKey::Space,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: Some(" ".to_owned()),
        },
    };
    let space_up = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Space),
            physical_key: PhysicalKey::Space,
            state: ElementState::Released,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };
    assert!(rt.batch(|| tree.dispatch_event(win, v, &space_down, &mut commands)));
    assert!(rt.enter(|| cb_sig.get_untracked()));
    assert!(rt.batch(|| tree.dispatch_event(win, v, &space_up, &mut commands)));
    assert!(!rt.enter(|| cb_sig.get_untracked()));

    // 3. 禁用 Checkbox 后点击被阻断.
    rt.batch(|| is_disabled.set(true));
    let _ = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: cb_center,
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerUp {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: cb_center,
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
    });
    assert!(!rt.enter(|| cb_sig.get_untracked()));

    // 4. 外部修改 Signal<bool> 仅触发 PAINT + A11Y (不脏 LAYOUT), Switch 正常响应点击与 Enter.
    rt.batch(|| cb_sig.set(true));
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::PAINT | DirtyFlags::A11Y));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: sw_center,
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerUp {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: sw_center,
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
    });
    assert!(rt.enter(|| sw_sig.get_untracked()));
    assert_eq!(*sw_log.borrow(), vec![true]);

    let enter_down = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Enter),
            physical_key: PhysicalKey::Enter,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };
    assert!(rt.batch(|| tree.dispatch_event(win, v, &enter_down, &mut commands)));
    assert!(!rt.enter(|| sw_sig.get_untracked()));
    rt.batch(|| sw_sig.set(true));
    let _ = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(
        tree.effective_semantics(sw_id)
            .expect("sw")
            .value
            .as_deref(),
        Some("true")
    );
}

#[test]
// 验证 Slider 拖拽, step 量化, 键盘步进与外部信号双向同步.
fn slider_drag_step_and_keyboard() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut val = rt.enter(|| create_signal(20.0_f64));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let obs_c = Rc::clone(&observed);

    // 宽 218px, 默认 Md thumb_size = 18px (r = 9px) -> 有效轨道 [9, 209] 长度 200px, 步进 5.0.
    let mut tree = mount_root_view(&rt, &patches, move || {
        column().child(
            slider(val, 0.0..=100.0)
                .step(5.0)
                .width(218.0)
                .aria_label("Volume")
                .on_change(move |v| obs_c.borrow_mut().push(v)),
        )
    });

    let v = Viewport::new(PhysicalSize::new(240, 60), 1.0);
    tree.layout(v);
    let win = WindowId::new(1);
    let mut commands = Vec::new();

    let col_id = tree.children(tree.root_id()).expect("root")[0];
    let slider_id = tree.children(col_id).expect("col")[0];
    let rect = tree.rect(slider_id).expect("slider rect");
    assert_eq!(rect.width(), 218.0);
    assert_eq!(
        tree.effective_semantics(slider_id)
            .expect("sem")
            .value
            .as_deref(),
        Some("20")
    );

    // 1. 点击轨道中点 (x = 9 + 100 = 109) -> 50.0, 然后向右拖拽到 x = 9 + 154 = 163 -> 量化到 75.0.
    let cy = rect.center().y;
    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(109.0, cy),
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
    });
    assert_eq!(rt.enter(|| val.get_untracked()), 50.0);

    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerMove {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                position: Point::new(163.0, cy),
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
    });
    assert_eq!(rt.enter(|| val.get_untracked()), 75.0);

    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerUp {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(163.0, cy),
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
    });
    assert_eq!(*observed.borrow(), vec![50.0, 75.0]);

    // 2. 键盘导航: ArrowRight (+5 -> 80), PageDown (-50 -> 30), End (100), Home (0).
    let press_key = |t: &mut opale_core::UiTree, key: NamedKey, cmds: &mut Vec<HostCommand>| {
        rt.batch(|| {
            t.dispatch_event(
                win,
                v,
                &PlatformEvent::KeyInput {
                    window: win,
                    event: KeyEvent {
                        logical_key: LogicalKey::Named(key),
                        physical_key: PhysicalKey::Unidentified(0),
                        state: ElementState::Pressed,
                        repeat: false,
                        modifiers: Modifiers::default(),
                        text: None,
                    },
                },
                cmds,
            );
        });
    };
    press_key(&mut tree, NamedKey::ArrowRight, &mut commands);
    assert_eq!(rt.enter(|| val.get_untracked()), 80.0);
    press_key(&mut tree, NamedKey::PageDown, &mut commands);
    assert_eq!(rt.enter(|| val.get_untracked()), 30.0);
    press_key(&mut tree, NamedKey::End, &mut commands);
    assert_eq!(rt.enter(|| val.get_untracked()), 100.0);
    press_key(&mut tree, NamedKey::Home, &mut commands);
    assert_eq!(rt.enter(|| val.get_untracked()), 0.0);

    // 3. 外部 Signal 写入仅触发 PAINT + A11Y, 不脏 LAYOUT.
    let _ = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    rt.batch(|| val.set(42.0));
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::PAINT | DirtyFlags::A11Y));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));
    assert_eq!(
        tree.effective_semantics(slider_id)
            .expect("sem")
            .value
            .as_deref(),
        Some("40")
    );
}

#[test]
// 验证外部信号作用域提前销毁后, Toggle 与 Slider 交互安全降级不 panic.
fn controls_tolerate_disposed_signal() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let (child_scope, checked, switched, slider_val) = rt.enter(|| {
        let child_scope = rt.root_scope().child();
        (
            child_scope,
            child_scope.create_signal(false),
            child_scope.create_signal(false),
            child_scope.create_signal(10.0_f64),
        )
    });

    let mut tree = mount_root_view(&rt, &patches, move || {
        column()
            .gap(8.0)
            .child(checkbox(checked))
            .child(switch(switched))
            .child(slider(slider_val, 0.0..=100.0).width(100.0))
    });
    tree.layout(vp());

    // 在用户交互前提前销毁外部信号所属作用域, 控件应安全退化而不 panic.
    rt.enter(|| child_scope.dispose());

    let col = tree.children(tree.root_id()).expect("root has child")[0];
    let items = tree.children(col).expect("column has children").to_vec();
    let win = WindowId::new(1);
    let mut cmds = Vec::new();
    for item in items {
        let rect = tree.rect(item).expect("control has laid-out rect");
        let center = rect.center();
        rt.batch(|| {
            tree.dispatch_event(
                win,
                vp(),
                &PlatformEvent::PointerDown {
                    window: win,
                    pointer: PointerId::PRIMARY,
                    pointer_type: PointerType::Mouse,
                    button: PointerButton::Left,
                    position: center,
                    modifiers: Modifiers::default(),
                },
                &mut cmds,
            );
            tree.dispatch_event(
                win,
                vp(),
                &PlatformEvent::PointerUp {
                    window: win,
                    pointer: PointerId::PRIMARY,
                    pointer_type: PointerType::Mouse,
                    button: PointerButton::Left,
                    position: center,
                    modifiers: Modifiers::default(),
                },
                &mut cmds,
            );
        });
    }
}
