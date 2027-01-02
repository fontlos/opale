//! Declarative text view tests (`Label`, `TextInput`, and `TextArea`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use opale_core::PatchQueue;
use opale_core::a11y::Role;
use opale_core::tree::DirtyFlags;
use opale_platform::event::{
    ElementState, ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey, PhysicalKey, PointerButton,
    PointerId, PointerType,
};
use opale_platform::window::PhysicalSize;
use opale_platform::{HostCommand, PlatformEvent, Point, Viewport, WindowId};
use opale_reactive::{ReactiveRuntime, create_signal};
use opale_scene::color::{Color, hex};
use opale_text::FontFamily;
use opale_view::mount::{drain_patches_until_quiescent, mount_root_view_with_text};
use opale_view::*;

use integration_tests::{
    build_counting_text_system, build_deterministic_text_system, collect_leaf_draw_ops, press_key,
    vp,
};

#[test]
// 验证 Label 仅改颜色跳过布局与重塑形, 改文本才标 LAYOUT|PAINT 并同步语义.
fn label_color_paint_only_and_text_relayout() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let shape_count = Rc::new(Cell::new(0_usize));
    let text = build_counting_text_system(Rc::clone(&shape_count));

    let mut content = rt.enter(|| create_signal("HI".to_owned()));
    let mut color = rt.enter(|| create_signal(Color::WHITE));

    let mut tree = mount_root_view_with_text(&rt, &patches, &text, || {
        column().child(
            label(content)
                .family(FontFamily::named("OpaleTest"))
                .font_size(20.0)
                .color(color),
        )
    });

    tree.layout(vp());
    let col_id = tree.children(tree.root_id()).expect("root")[0];
    let label_id = tree.children(col_id).expect("col")[0];

    let initial_rect = tree.rect(label_id).expect("label rect");
    assert!(initial_rect.width() > 20.0);
    assert_eq!(
        tree.semantics(label_id)
            .map(|s| (s.role, s.label.as_deref())),
        Some((Role::Label, Some("HI")))
    );

    // 1. 仅改变颜色: 只标 PAINT, 完全跳过 LAYOUT 与重塑形.
    rt.batch(|| color.set(Color::from_rgb8(255, 0, 0)));
    let color_touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(color_touched.contains(DirtyFlags::PAINT));
    assert!(!color_touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

    // 触发一次 layout 确认缓存完全命中 (TextSystem::layout 计数仍为 1).
    tree.layout(vp());
    assert_eq!(shape_count.get(), 1);

    // 2. 改变文本内容: 标 LAYOUT | PAINT 并同步更新无障碍 Semantics::label.
    rt.batch(|| content.set("HELLO WORLD".to_owned()));
    let text_touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(text_touched.contains(DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::A11Y));
    assert_eq!(
        tree.semantics(label_id).map(|s| s.label.as_deref()),
        Some(Some("HELLO WORLD"))
    );

    tree.layout(vp());
    let wider_rect = tree.rect(label_id).expect("wider label rect");
    assert!(wider_rect.width() > initial_rect.width() * 3.0);
}

#[test]
// 验证 TextInput 聚焦, 键盘编辑, 提交回调与点击外部失焦.
fn text_input_focus_edit_and_blur() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text = build_deterministic_text_system();
    let mut value = rt.enter(|| create_signal(String::new()));

    let changes = Rc::new(RefCell::new(Vec::<String>::new()));
    let submitted = Rc::new(RefCell::new(Vec::<String>::new()));
    let changes_cb = Rc::clone(&changes);
    let submitted_cb = Rc::clone(&submitted);

    let mut tree = mount_root_view_with_text(&rt, &patches, &text, move || {
        column()
            .gap(10.0)
            .child(
                text_input(value)
                    .family(FontFamily::named("OpaleTest"))
                    .font_size(16.0)
                    .size(180.0, 36.0)
                    .aria_label("Username")
                    .on_change(move |s| changes_cb.borrow_mut().push(s.to_owned()))
                    .on_submit(move |s| submitted_cb.borrow_mut().push(s.to_owned())),
            )
            .child(container().size(180.0, 36.0).background(hex(0x313244)))
    });

    let win = WindowId::new(1);
    let vp = Viewport::new(PhysicalSize::new(220, 120), 1.0);
    tree.layout(vp);

    let col_id = tree.children(tree.root_id()).expect("root")[0];
    let input_id = tree.children(col_id).expect("col")[0];
    let mut commands = Vec::new();

    // 1. 点击输入框获取焦点并开启 IME + 报告光标区域.
    let click_input = PlatformEvent::PointerDown {
        window: win,
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(20.0, 18.0),
        modifiers: Modifiers::default(),
    };
    rt.batch(|| {
        tree.dispatch_event(win, vp, &click_input, &mut commands);
    });
    drain_patches_until_quiescent(&rt, &mut tree, &patches);

    assert_eq!(tree.focused(), Some(input_id));
    assert!(commands.contains(&HostCommand::SetImeAllowed {
        window: win,
        allowed: true,
    }));
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, HostCommand::SetImeArea { window, .. } if *window == win))
    );

    // 2. 键盘输入 "ABC" -> 左移插入 'X' -> Backspace -> Home + Delete -> End + '!' -> Enter.
    let sequence = [
        press_key(win, LogicalKey::Character("A".into()), Some("A")),
        press_key(win, LogicalKey::Character("B".into()), Some("B")),
        press_key(win, LogicalKey::Character("C".into()), Some("C")),
        press_key(win, LogicalKey::Named(NamedKey::ArrowLeft), None),
        press_key(win, LogicalKey::Character("X".into()), Some("X")),
        press_key(win, LogicalKey::Named(NamedKey::Backspace), None),
        press_key(win, LogicalKey::Named(NamedKey::Home), None),
        press_key(win, LogicalKey::Named(NamedKey::Delete), None),
        press_key(win, LogicalKey::Named(NamedKey::End), None),
        press_key(win, LogicalKey::Character("!".into()), Some("!")),
        // Ctrl+A 组合键不得当作普通字符插入.
        PlatformEvent::KeyInput {
            window: win,
            event: KeyEvent {
                logical_key: LogicalKey::Character("a".into()),
                physical_key: PhysicalKey::KeyA,
                state: ElementState::Pressed,
                repeat: false,
                modifiers: Modifiers {
                    control: true,
                    ..Modifiers::default()
                },
                text: Some("a".to_owned()),
            },
        },
        press_key(win, LogicalKey::Named(NamedKey::Enter), Some("\r")),
    ];

    for ev in &sequence {
        rt.batch(|| {
            tree.dispatch_event(win, vp, ev, &mut commands);
        });
        drain_patches_until_quiescent(&rt, &mut tree, &patches);
    }

    assert_eq!(rt.enter(|| value.get()), "BC!");
    assert_eq!(*submitted.borrow(), vec!["BC!".to_owned()]);
    assert_eq!(changes.borrow().last().map(String::as_str), Some("BC!"));
    assert_eq!(
        tree.semantics(input_id).map(|s| (
            s.role,
            s.label.as_deref(),
            s.value.as_deref(),
            s.focusable
        )),
        Some((Role::TextInput, Some("Username"), Some("BC!"), true))
    );

    // 3. 外部直接修改 Signal 后回流同步到输入框.
    rt.batch(|| value.set("OK".to_owned()));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    rt.batch(|| {
        tree.dispatch_event(
            win,
            vp,
            &press_key(win, LogicalKey::Named(NamedKey::End), None),
            &mut commands,
        );
        tree.dispatch_event(
            win,
            vp,
            &press_key(win, LogicalKey::Character("2".into()), Some("2")),
            &mut commands,
        );
    });
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(rt.enter(|| value.get()), "OK2");

    // 4. 点击外部非可聚焦兄弟节点 -> 自动失焦并关闭 IME.
    commands.clear();
    let click_outside = PlatformEvent::PointerDown {
        window: win,
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(20.0, 60.0),
        modifiers: Modifiers::default(),
    };
    rt.batch(|| {
        tree.dispatch_event(win, vp, &click_outside, &mut commands);
    });
    assert_eq!(tree.focused(), None);
    assert!(commands.contains(&HostCommand::SetImeAllowed {
        window: win,
        allowed: false,
    }));
}

#[test]
// 验证 TextInput 的 IME 预编辑, 提交, UTF-8 退格与失焦清理.
fn text_input_ime_and_utf8() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text = build_deterministic_text_system();
    let value = rt.enter(|| create_signal("Hi ".to_owned()));

    let mut tree = mount_root_view_with_text(&rt, &patches, &text, move || {
        text_input(value)
            .family(FontFamily::named("OpaleTest"))
            .font_size(16.0)
            .size(180.0, 36.0)
    });

    let win = WindowId::new(1);
    let vp = Viewport::new(PhysicalSize::new(200, 80), 1.0);
    tree.layout(vp);

    let input_id = tree.children(tree.root_id()).expect("root")[0];
    let mut commands = Vec::new();
    tree.set_focus(win, &vp, Some(input_id), &mut commands);

    // 1. IME Preedit 不得污染已提交的 Signal<String>, 且会刷新 SetImeArea.
    commands.clear();
    rt.batch(|| {
        tree.dispatch_event(
            win,
            vp,
            &PlatformEvent::Ime {
                window: win,
                event: ImeEvent::Preedit {
                    text: "nihao".to_owned(),
                    cursor: Some((0, 5)),
                },
            },
            &mut commands,
        );
    });
    assert_eq!(rt.enter(|| value.get()), "Hi ");
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, HostCommand::SetImeArea { .. }))
    );

    // 2. IME Commit 提交中文并推进光标; 随后的 Backspace 按 UTF-8 字符边界安全删除.
    rt.batch(|| {
        tree.dispatch_event(
            win,
            vp,
            &PlatformEvent::Ime {
                window: win,
                event: ImeEvent::Commit("你好".to_owned()),
            },
            &mut commands,
        );
    });
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(rt.enter(|| value.get()), "Hi 你好");

    rt.batch(|| {
        tree.dispatch_event(
            win,
            vp,
            &press_key(win, LogicalKey::Named(NamedKey::Backspace), None),
            &mut commands,
        );
    });
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(rt.enter(|| value.get()), "Hi 你");

    // 3. 未提交的 Preedit 在失焦时被清空且发出 SetImeAllowed(false).
    commands.clear();
    rt.batch(|| {
        tree.dispatch_event(
            win,
            vp,
            &PlatformEvent::Ime {
                window: win,
                event: ImeEvent::Preedit {
                    text: "abc".to_owned(),
                    cursor: None,
                },
            },
            &mut commands,
        );
    });
    tree.set_focus(win, &vp, None, &mut commands);
    assert_eq!(rt.enter(|| value.get()), "Hi 你");
    assert!(commands.contains(&HostCommand::SetImeAllowed {
        window: win,
        allowed: false,
    }));
}

#[test]
// 验证 TextInput 跳过自身编辑回流补丁, 且点击时自动清理未提交 preedit.
fn text_input_sync_dedup_and_click_preedit() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();
    let mut value = rt.enter(|| create_signal("hi".to_owned()));

    let mut tree = mount_root_view_with_text(&rt, &patches, &text_system, move || {
        text_input(value).size(180.0, 36.0)
    });

    // 首次挂载期间已由 mount_root_view_with_text 落地 Semantics, 无剩余待决补丁.
    let input_id = tree.children(tree.root_id()).expect("root")[0];
    assert_eq!(
        tree.semantics(input_id).and_then(|s| s.value.as_deref()),
        Some("hi")
    );
    assert!(drain_patches_until_quiescent(&rt, &mut tree, &patches).is_empty());

    let win = WindowId::new(1);
    tree.layout(vp());
    let mut commands = Vec::new();

    // 点击聚焦并输入字符 '!' -> 自身编辑写回 Signal 触发的 Effect 回显也不应产生冗余 LAYOUT/PAINT patch.
    let click = PlatformEvent::PointerDown {
        window: win,
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(40.0, 18.0),
        modifiers: Modifiers::default(),
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &click, &mut commands));
    let _ = drain_patches_until_quiescent(&rt, &mut tree, &patches);

    let key = PlatformEvent::KeyInput {
        window: win,
        event: opale_platform::event::KeyEvent {
            logical_key: LogicalKey::Character("!".to_owned()),
            physical_key: PhysicalKey::Unidentified(0),
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: Some("!".to_owned()),
        },
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &key, &mut commands));
    let self_echo_touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(self_echo_touched.contains(DirtyFlags::A11Y));
    assert!(!self_echo_touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::PAINT));
    assert_eq!(rt.enter(|| value.get()), "hi!");

    // 外部直接写入 Signal -> 必须触发 LAYOUT | PAINT 同步补丁.
    rt.batch(|| value.set("ext".to_owned()));
    let external_touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(external_touched.contains(DirtyFlags::LAYOUT | DirtyFlags::PAINT));

    // IME preedit 期间点击固定高度文本框 -> 清理 preedit 且仅标 PAINT (零整树重排).
    tree.layout(vp());
    tree.paint(&mut opale_scene::Scene::new());
    let preedit = PlatformEvent::Ime {
        window: win,
        event: ImeEvent::Preedit {
            text: "ni".to_owned(),
            cursor: Some((2, 2)),
        },
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &preedit, &mut commands));
    tree.layout(vp());
    tree.paint(&mut opale_scene::Scene::new());

    let input_id = tree.children(tree.root_id()).expect("root")[0];
    assert!(
        !tree
            .dirty_flags(input_id)
            .expect("input")
            .intersects(DirtyFlags::LAYOUT | DirtyFlags::PAINT)
    );
    rt.batch(|| tree.dispatch_event(win, vp(), &click, &mut commands));
    let dirty_after = tree.dirty_flags(input_id).expect("input");
    assert!(dirty_after.contains(DirtyFlags::PAINT));
    assert!(!dirty_after.contains(DirtyFlags::LAYOUT));
}

#[test]
// 验证禁用态 TextInput 抑制焦点视觉, 正常单行敲字仅标 PAINT 跳过重排.
fn text_input_disabled_and_paint_only_typing() {
    use opale_scene::{Brush, DrawOp, Scene};

    use opale_view::theme::Theme;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();
    let value = rt.enter(|| create_signal(String::new()));
    let mut disabled = rt.enter(|| create_signal(false));

    let mut tree = mount_root_view_with_text(&rt, &patches, &text_system, move || {
        text_input(value).size(180.0, 36.0).disabled(disabled)
    });

    let win = WindowId::new(1);
    tree.layout(vp());
    tree.paint(&mut Scene::new());
    let mut commands = Vec::new();

    let dis_id = tree.children(tree.root_id()).expect("root")[0];
    let input_id = tree.children(dis_id).expect("disabled")[0];

    // 1. 点击聚焦并键入字符 -> 固定高度单行输入框仅标 PAINT, 绝不触发 LAYOUT.
    let click = PlatformEvent::PointerDown {
        window: win,
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(20.0, 18.0),
        modifiers: Modifiers::default(),
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &click, &mut commands));
    tree.layout(vp());
    tree.paint(&mut Scene::new());

    let key_a = PlatformEvent::KeyInput {
        window: win,
        event: opale_platform::event::KeyEvent {
            logical_key: LogicalKey::Character("a".to_owned()),
            physical_key: PhysicalKey::KeyA,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: Some("a".to_owned()),
        },
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &key_a, &mut commands));
    let dirty = tree.dirty_flags(input_id).expect("input");
    assert!(dirty.contains(DirtyFlags::PAINT));
    assert!(!dirty.contains(DirtyFlags::LAYOUT));

    // 2. 禁用 TextInput (即使尚未调用 reconcile_interaction) -> 视觉上抑制焦点边框与光标绘制.
    rt.batch(|| disabled.set(true));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);

    let dark = Theme::dark();
    let mut scene = Scene::new();
    tree.paint(&mut scene);
    let mut ops = Vec::new();
    collect_leaf_draw_ops(scene.ops(), &mut ops);

    let border_color = ops.iter().find_map(|op| match op {
        DrawOp::StrokeRoundedRect {
            brush: Brush::Solid(c),
            ..
        } => Some(*c),
        _ => None,
    });
    assert_eq!(border_color, Some(dark.colors.border));
    let drew_caret = ops.iter().any(|op| {
        matches!(
            op,
            DrawOp::FillRect {
                brush: Brush::Solid(c),
                ..
            } if *c == dark.colors.caret
        )
    });
    assert!(!drew_caret);
}

#[test]
// 验证 TextInput 水平滚动跟随光标与多字节 UTF-8 左右导航.
fn text_input_scroll_and_utf8_nav() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();
    let value = rt.enter(|| create_signal("a你😀b".to_owned()));

    // 窄输入框 (60px 宽, 内宽 36px) 触发水平滚动; 同时验证多字节 UTF-8 字符边界导航.
    let mut tree = mount_root_view_with_text(&rt, &patches, &text_system, move || {
        container()
            .align(opale_core::layout::Alignment::TOP_LEFT)
            .child(
                text_input(value)
                    .family(FontFamily::named("OpaleTest"))
                    .font_size(16.0)
                    .size(60.0, 34.0),
            )
    });

    let win = WindowId::new(1);
    tree.layout(vp());
    let mut commands = Vec::new();

    // 点击聚焦并移动至末尾 (End), 再依次左移跨过 'b' / '😀' / '你', 删除 '😀'.
    let click = PlatformEvent::PointerDown {
        window: win,
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(50.0, 17.0),
        modifiers: Modifiers::default(),
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &click, &mut commands));

    let press_named = |named: NamedKey| PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(named),
            physical_key: PhysicalKey::Unidentified(0),
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };

    for ev in [
        press_named(NamedKey::End),
        press_named(NamedKey::ArrowLeft),
        press_named(NamedKey::Backspace),
        press_named(NamedKey::Home),
        press_named(NamedKey::Delete),
    ] {
        rt.batch(|| tree.dispatch_event(win, vp(), &ev, &mut commands));
        drain_patches_until_quiescent(&rt, &mut tree, &patches);
    }
    assert_eq!(rt.enter(|| value.get()), "你b");

    // 连续追加超出可视宽度的 ASCII 文本, 验证 IME 区域坐标始终被夹紧在输入框可视范围内 (触发水平滚动).
    commands.clear();
    for _ in 0..10 {
        let ev = PlatformEvent::KeyInput {
            window: win,
            event: KeyEvent {
                logical_key: LogicalKey::Character("W".to_owned()),
                physical_key: PhysicalKey::KeyW,
                state: ElementState::Pressed,
                repeat: false,
                modifiers: Modifiers::default(),
                text: Some("W".to_owned()),
            },
        };
        rt.batch(|| tree.dispatch_event(win, vp(), &ev, &mut commands));
    }
    let last_ime_area = commands
        .iter()
        .rev()
        .find_map(|cmd| match cmd {
            HostCommand::SetImeArea { area, .. } => Some(*area),
            _ => None,
        })
        .expect("expected SetImeArea after typing");
    assert!(
        last_ime_area.x0 >= 12.0 && last_ime_area.x0 <= 48.0,
        "expected scrolled caret x to stay inside [12..48], got {last_ime_area:?}"
    );
}

#[test]
// 验证 TextInput 键盘选区, 按词编辑, 鼠标拖拽/多击选区与高亮绘制.
fn text_input_selection_and_drag() {
    use opale_scene::{Brush, DrawOp, Scene};
    use opale_theme::Theme;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();
    let value = rt.enter(|| create_signal("hello world".to_owned()));

    let mut tree = mount_root_view_with_text(&rt, &patches, &text_system, move || {
        column().child(
            text_input(value)
                .family(FontFamily::named("OpaleTest"))
                .font_size(20.0)
                .width(240.0),
        )
    });

    let v = Viewport::new(PhysicalSize::new(260, 80), 1.0);
    tree.layout(v);
    let win = WindowId::new(1);
    let mut commands = Vec::new();

    let col_id = tree.children(tree.root_id()).expect("root")[0];
    let input_id = tree.children(col_id).expect("col")[0];
    let rect = tree.rect(input_id).expect("input rect");

    // 1. 点击输入框右侧聚焦 (光标落到末尾).
    let click_end = Point::new(rect.x1 - 15.0, rect.center().y);
    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: click_end,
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
                position: click_end,
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
    });

    let primary_mods = if cfg!(target_os = "macos") {
        Modifiers {
            meta: true,
            ..Modifiers::default()
        }
    } else {
        Modifiers {
            control: true,
            ..Modifiers::default()
        }
    };

    // 2. Shift + Primary + ArrowLeft 选中 "world", 绘制中应出现 Theme::dark().colors.selection 高亮矩形.
    let select_word_left = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::ArrowLeft),
            physical_key: PhysicalKey::Unidentified(0),
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers {
                shift: true,
                ..primary_mods
            },
            text: None,
        },
    };
    assert!(rt.batch(|| tree.dispatch_event(win, v, &select_word_left, &mut commands)));

    let mut scene = Scene::new();
    tree.paint(&mut scene);
    let sel_color = Theme::dark().colors.selection;
    let mut found_selection = false;
    let mut stack = vec![scene.as_fragment().clone()];
    while let Some(frag) = stack.pop() {
        for op in frag.ops() {
            match op {
                DrawOp::FillRect {
                    brush: Brush::Solid(c),
                    ..
                } if *c == sel_color => found_selection = true,
                DrawOp::IncludeFragment { fragment, .. } => stack.push((**fragment).clone()),
                _ => {}
            }
        }
    }
    assert!(
        found_selection,
        "expected selection highlight FillRect in painted scene"
    );

    // 3. 输入字符 "rust" 直接替换选中的 "world" -> "hello rust".
    let type_rust = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Character("r".to_owned()),
            physical_key: PhysicalKey::Unidentified(0),
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: Some("rust".to_owned()),
        },
    };
    assert!(rt.batch(|| tree.dispatch_event(win, v, &type_rust, &mut commands)));
    assert_eq!(rt.enter(|| value.get_untracked()), "hello rust");

    // 4. Primary + A 全选后按 Backspace 清空全文.
    let select_all = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Character("a".to_owned()),
            physical_key: PhysicalKey::KeyA,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: primary_mods,
            text: None,
        },
    };
    let backspace = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Backspace),
            physical_key: PhysicalKey::Unidentified(0),
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };
    assert!(rt.batch(|| tree.dispatch_event(win, v, &select_all, &mut commands)));
    assert!(rt.batch(|| tree.dispatch_event(win, v, &backspace, &mut commands)));
    assert_eq!(rt.enter(|| value.get_untracked()), "");

    // 5. 写入 "alpha beta" 后拖拽选区替换前缀.
    let insert_ab = PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: LogicalKey::Character("a".to_owned()),
            physical_key: PhysicalKey::Unidentified(0),
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: Some("alpha beta".to_owned()),
        },
    };
    assert!(rt.batch(|| tree.dispatch_event(win, v, &insert_ab, &mut commands)));
    // 每字符 12px, padding.left = 12px -> x=12 为索引 0, x=72 为索引 5 ("alpha").
    let drag_start = Point::new(rect.x0 + 12.0, rect.center().y);
    let drag_end = Point::new(rect.x0 + 72.0, rect.center().y);
    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: drag_start,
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
                position: drag_end,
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
                position: drag_end,
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
    });
    assert!(rt.batch(|| tree.dispatch_event(win, v, &backspace, &mut commands)));
    assert_eq!(rt.enter(|| value.get_untracked()), " beta");
}

#[test]
// 验证 TextArea 多行换行, 垂直导航, Home/End, 滚动条拖拽与选区高亮.
fn text_area_multiline_nav_and_scroll() {
    use opale_platform::event::ScrollDelta;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();
    let value = rt.enter(|| create_signal("AAAA\nBBBB\nCCCC".to_owned()));

    let mut tree = mount_root_view_with_text(&rt, &patches, &text_system, move || {
        column().child(
            text_area(value)
                .family(FontFamily::named("OpaleTest"))
                .font_size(16.0)
                .rows(2)
                .width(180.0)
                .aria_label("Notes"),
        )
    });

    let v = Viewport::new(PhysicalSize::new(220, 120), 1.0);
    tree.layout(v);
    let win = WindowId::new(1);
    let mut commands = Vec::new();

    let col_id = tree.children(tree.root_id()).expect("root")[0];
    let area_id = tree.children(col_id).expect("col")[0];
    let rect = tree.rect(area_id).expect("area rect");
    assert_eq!(
        tree.effective_semantics(area_id)
            .expect("sem")
            .label
            .as_deref(),
        Some("Notes")
    );

    let key_ev = |k: LogicalKey, mods: Modifiers, text: Option<&str>| PlatformEvent::KeyInput {
        window: win,
        event: KeyEvent {
            logical_key: k,
            physical_key: PhysicalKey::Unidentified(0),
            state: ElementState::Pressed,
            repeat: false,
            modifiers: mods,
            text: text.map(str::to_owned),
        },
    };
    let primary_mods = if cfg!(target_os = "macos") {
        Modifiers {
            meta: true,
            ..Modifiers::default()
        }
    } else {
        Modifiers {
            control: true,
            ..Modifiers::default()
        }
    };

    // 1. 点击聚焦并跳到文档末尾 (Primary + End), 按 Enter 插入第 4 行 "DDDD".
    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: rect.center(),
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
                position: rect.center(),
                modifiers: Modifiers::default(),
            },
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &key_ev(LogicalKey::Named(NamedKey::End), primary_mods, None),
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &key_ev(
                LogicalKey::Named(NamedKey::Enter),
                Modifiers::default(),
                None,
            ),
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &key_ev(
                LogicalKey::Character("D".to_owned()),
                Modifiers::default(),
                Some("DDDD"),
            ),
            &mut commands,
        );
    });
    assert_eq!(rt.enter(|| value.get_untracked()), "AAAA\nBBBB\nCCCC\nDDDD");
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, HostCommand::SetImeArea { .. }))
    );

    // 2. 上移两行 (ArrowUp x2) 到第 2 行 ("BBBB") 末尾, 按 Home 跳至该行首并插入 ">".
    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &key_ev(
                LogicalKey::Named(NamedKey::ArrowUp),
                Modifiers::default(),
                None,
            ),
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &key_ev(
                LogicalKey::Named(NamedKey::ArrowUp),
                Modifiers::default(),
                None,
            ),
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &key_ev(
                LogicalKey::Named(NamedKey::Home),
                Modifiers::default(),
                None,
            ),
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &key_ev(
                LogicalKey::Character(">".to_owned()),
                Modifiers::default(),
                Some(">"),
            ),
            &mut commands,
        );
    });
    assert_eq!(
        rt.enter(|| value.get_untracked()),
        "AAAA\n>BBBB\nCCCC\nDDDD"
    );

    // 3. 滚轮滚动在溢出内容下可正常消费.
    let scrolled = rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &PlatformEvent::Scroll {
                window: win,
                position: rect.center(),
                delta: ScrollDelta::Pixels { x: 0.0, y: -30.0 },
                modifiers: Modifiers::default(),
            },
            &mut commands,
        )
    });
    assert!(scrolled);

    // 4. Primary + Home 跳到文档首, Shift + ArrowDown 跨行选区后按 Backspace 删除第一行前缀.
    rt.batch(|| {
        tree.dispatch_event(
            win,
            v,
            &key_ev(LogicalKey::Named(NamedKey::Home), primary_mods, None),
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &key_ev(
                LogicalKey::Named(NamedKey::ArrowDown),
                Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
                None,
            ),
            &mut commands,
        );
        tree.dispatch_event(
            win,
            v,
            &key_ev(
                LogicalKey::Named(NamedKey::Backspace),
                Modifiers::default(),
                None,
            ),
            &mut commands,
        );
    });
    assert_eq!(rt.enter(|| value.get_untracked()), ">BBBB\nCCCC\nDDDD");
}

#[test]
// 验证非交互 layout_display 产出一致的字形与尺寸, 同时释放后端命中测试元数据.
fn display_layout_drops_hit_test() {
    use opale_text::TextStyle;

    let text_system = build_deterministic_text_system();
    let style = TextStyle::default()
        .with_family(FontFamily::named("OpaleTest"))
        .with_font_size(16.0);

    let interactive = text_system
        .borrow_mut()
        .layout("Hello Opale", &style, Some(120.0));
    let display = text_system
        .borrow_mut()
        .layout_display("Hello Opale", &style, Some(120.0));

    assert!(interactive.has_hit_test());
    assert!(!display.has_hit_test());
    assert_eq!(display.size(), interactive.size());
    assert_eq!(display.lines(), interactive.lines());
    assert_eq!(display.runs(), interactive.runs());
}
