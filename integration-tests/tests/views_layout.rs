//! Declarative box layout, styling, modifiers, and control-flow (`Show`/`Match`/`ForEach`) tests.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use opale_core::PatchQueue;
use opale_core::tree::DirtyFlags;
use opale_platform::event::{Modifiers, PointerButton, PointerId, PointerType};
use opale_platform::window::PhysicalSize;
use opale_platform::{PlatformEvent, Point, Rect, Viewport, WindowId};
use opale_reactive::{ReactiveRuntime, create_signal, on_cleanup};
use opale_scene::color::{Color, hex};
use opale_text::NoopTextSystem;
use opale_view::mount::{View, drain_patches_until_quiescent, mount_root_view, shared_text_system};
use opale_view::*;

use integration_tests::{collect_leaf_draw_ops, vp};

#[test]
// 验证响应式 background 变更仅标 PAINT 脏位, 不触发任何布局重算.
fn reactive_bg_paint_only() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut active = rt.enter(|| create_signal(false));

    let mut tree = mount_root_view(&rt, &patches, || {
        column()
            .background(move || {
                if active.get() {
                    Color::from_rgb8(255, 0, 0)
                } else {
                    Color::from_rgb8(0, 0, 255)
                }
            })
            .child(container().size(40.0, 40.0))
    });

    tree.layout(vp());
    assert!(
        !tree
            .dirty_flags(tree.root_id())
            .expect("root exists")
            .intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT)
    );

    rt.batch(|| active.set(true));
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);

    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));
}

#[test]
// 验证无样式 Flex 直接挂载为单节点, 附加盒样式时自动包裹 BoxWidget.
fn flex_zero_wrapper_when_unstyled() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    // 无盒样式: RootHost + Flex + 2 rect = 4 个节点 (零多余包装).
    let plain_tree = mount_root_view(&rt, &patches, || {
        row()
            .gap(8.0)
            .child(container().size(10.0, 10.0))
            .child(container().size(10.0, 10.0))
    });
    assert_eq!(plain_tree.len(), 4);

    // 带背景/内边距 (同时验证 .children 直接接收迭代器): RootHost + ContainerWidget + Flex + 2 rect = 5 个节点.
    let styled_tree = mount_root_view(&rt, &patches, || {
        row()
            .gap(8.0)
            .padding(12.0)
            .background(hex(0x1e1e2e))
            .children((0..2).map(|_| container().size(10.0, 10.0)))
    });
    assert_eq!(styled_tree.len(), 5);
}

#[test]
// 验证 Show 显隐切换正确挂载/卸载子树并级联销毁隐式分支作用域.
fn show_mount_unmount_scope() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut visible = rt.enter(|| create_signal(true));
    let cleanups = Rc::new(Cell::new(0_usize));
    let branch_signal = Rc::new(RefCell::new(None));

    let cleanups_ref = Rc::clone(&cleanups);
    let sig_slot = Rc::clone(&branch_signal);
    let mut tree = mount_root_view(&rt, &patches, || {
        show(
            move || visible.get(),
            move || {
                // 在 show 分支内直接调用隐式 create_signal/on_cleanup, 应自动归属该分支子作用域.
                let local = create_signal(42_i32);
                *sig_slot.borrow_mut() = Some(local);
                let c = Rc::clone(&cleanups_ref);
                on_cleanup(move || c.set(c.get() + 1));
                container().size(20.0, 20.0)
            },
        )
    });

    // RootHost + SlotWidget + ContainerWidget = 3 nodes.
    assert_eq!(tree.len(), 3);
    assert_eq!(cleanups.get(), 0);
    let first_sig = branch_signal.borrow().expect("branch created signal");
    rt.enter(|| assert!(first_sig.is_alive()));

    rt.batch(|| visible.set(false));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(tree.len(), 2);
    assert_eq!(cleanups.get(), 1);
    rt.enter(|| assert!(!first_sig.is_alive()));

    // 再次切回 true 重新挂载新分支.
    rt.batch(|| visible.set(true));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(tree.len(), 3);
    assert_eq!(cleanups.get(), 1);
}

#[test]
// 验证 ForEach 按 key 复用存活节点与作用域, 移除项级联清理.
fn for_each_keyed_reconcile() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut items = rt.enter(|| create_signal(vec![1_u32, 2, 3]));
    let disposed = Rc::new(RefCell::new(Vec::<u32>::new()));

    let disposed_ref = Rc::clone(&disposed);
    let mut tree = mount_root_view(&rt, &patches, || {
        for_each(
            move || items.get(),
            |&id| id,
            move |id| {
                let log = Rc::clone(&disposed_ref);
                on_cleanup(move || log.borrow_mut().push(id));
                container().size(16.0, 16.0)
            },
        )
        .gap(4.0)
        .horizontal()
    });

    let list_id = tree.children(tree.root_id()).expect("root")[0];
    let initial_children = tree.children(list_id).expect("list").to_vec();
    assert_eq!(initial_children.len(), 3);
    let node_1 = initial_children[0];
    let node_3 = initial_children[2];

    // 移除 key=2, 调换 3 与 1 的顺序, 并新增 key=4.
    rt.batch(|| items.set(vec![3, 1, 4]));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);

    let updated_children = tree.children(list_id).expect("list").to_vec();
    assert_eq!(updated_children.len(), 3);
    // key=3 与 key=1 复用了原始 NodeId!
    assert_eq!(updated_children[0], node_3);
    assert_eq!(updated_children[1], node_1);
    assert_eq!(*disposed.borrow(), vec![2]);
}

#[test]
// 验证 ViewExt 外修饰符与 Option<V> 静态可选视图布局正确.
fn view_ext_and_option_layout() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    let mut tree = mount_root_view(&rt, &patches, || {
        let maybe_none: Option<Container> = None;
        let maybe_some = Some(container().size(20.0, 20.0));
        row()
            .child(maybe_none)
            .child(maybe_some.margin((10.0, 5.0)))
            .child(container().size(30.0, 10.0).clip().centered().expanded(1.0))
    });

    tree.layout(vp());
    let row_id = tree.children(tree.root_id()).expect("root")[0];
    let children = tree.children(row_id).expect("row");
    assert_eq!(children.len(), 3);
    // 第二个子项 20x20 加 (10, 5) margin -> 占 40x30.
    assert_eq!(
        tree.rect(children[1]),
        Some(Rect::new(0.0, 0.0, 40.0, 30.0))
    );
    // 第三个 expanded(1.0) 占据剩余 160 宽度.
    assert_eq!(
        tree.rect(children[2]),
        Some(Rect::new(40.0, 0.0, 200.0, 100.0))
    );
}

#[test]
// 验证 Show::fallback 双分支原子切换并销毁旧分支作用域.
fn show_fallback_branch_swap() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut logged_in = rt.enter(|| create_signal(false));
    let events = Rc::new(RefCell::new(Vec::<&'static str>::new()));

    let log_then = Rc::clone(&events);
    let log_else = Rc::clone(&events);
    let mut tree = mount_root_view(&rt, &patches, || {
        show(
            move || logged_in.get(),
            move || {
                let l = Rc::clone(&log_then);
                l.borrow_mut().push("mount:then");
                let c = Rc::clone(&log_then);
                on_cleanup(move || c.borrow_mut().push("drop:then"));
                container().size(40.0, 20.0)
            },
        )
        .fallback(move || {
            let l = Rc::clone(&log_else);
            l.borrow_mut().push("mount:else");
            let c = Rc::clone(&log_else);
            on_cleanup(move || c.borrow_mut().push("drop:else"));
            container().size(20.0, 20.0)
        })
    });

    // 初始 cond=false: 应挂载 fallback 分支 (RootHost + SlotWidget + else rect = 3).
    assert_eq!(tree.len(), 3);
    assert_eq!(*events.borrow(), vec!["mount:else"]);

    // 切为 true: 先销毁 else 作用域, 再挂载 then 分支.
    rt.batch(|| logged_in.set(true));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(tree.len(), 3);
    assert_eq!(
        *events.borrow(),
        vec!["mount:else", "drop:else", "mount:then"]
    );

    // 重复写入 true 不得重建分支.
    rt.batch(|| logged_in.set(true));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(
        *events.borrow(),
        vec!["mount:else", "drop:else", "mount:then"]
    );

    // 切回 false: 销毁 then 作用域, 重新挂载 else 分支.
    rt.batch(|| logged_in.set(false));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(tree.len(), 3);
    assert_eq!(
        *events.borrow(),
        vec![
            "mount:else",
            "drop:else",
            "mount:then",
            "drop:then",
            "mount:else"
        ]
    );
}

#[test]
// 验证 match_view 等值 key 去重保活子树, 切换分支销毁旧作用域.
fn match_view_key_dedup_and_swap() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Tab {
        Home,
        Settings,
        About,
    }

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut score = rt.enter(|| create_signal(1_usize));
    let events = Rc::new(RefCell::new(Vec::<&'static str>::new()));

    let log = Rc::clone(&events);
    let mut tree = mount_root_view(&rt, &patches, || {
        match_view(
            move || match score.get() {
                0..=5 => Tab::Home,
                6..=10 => Tab::Settings,
                _ => Tab::About,
            },
            move |tab| {
                let l = Rc::clone(&log);
                match tab {
                    Tab::Home => {
                        l.borrow_mut().push("mount:home");
                        let c = Rc::clone(&log);
                        on_cleanup(move || c.borrow_mut().push("drop:home"));
                        container().size(10.0, 10.0).into_any()
                    }
                    Tab::Settings => {
                        l.borrow_mut().push("mount:settings");
                        let c = Rc::clone(&log);
                        on_cleanup(move || c.borrow_mut().push("drop:settings"));
                        row().child(container().size(10.0, 10.0)).into_any()
                    }
                    Tab::About => {
                        l.borrow_mut().push("mount:about");
                        let c = Rc::clone(&log);
                        on_cleanup(move || c.borrow_mut().push("drop:about"));
                        container().size(30.0, 10.0).into_any()
                    }
                }
            },
        )
    });

    assert_eq!(*events.borrow(), vec!["mount:home"]);
    let home_slot_children = tree
        .children(tree.children(tree.root_id()).expect("root")[0])
        .expect("slot")
        .to_vec();

    // score 1 -> 4 仍映射到 Tab::Home, 应零重建并复用原节点.
    rt.batch(|| score.set(4));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(*events.borrow(), vec!["mount:home"]);
    assert_eq!(
        tree.children(tree.children(tree.root_id()).expect("root")[0])
            .expect("slot"),
        home_slot_children.as_slice()
    );

    // 切换至 Tab::Settings -> 销毁 home 作用域并挂载 settings (多 1 个 Flex 节点).
    rt.batch(|| score.set(8));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(tree.len(), 4);
    assert_eq!(
        *events.borrow(),
        vec!["mount:home", "drop:home", "mount:settings"]
    );

    // 切换至 Tab::About -> 销毁 settings 作用域并移除整棵 settings 子树.
    rt.batch(|| score.set(20));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(tree.len(), 3);
    assert_eq!(
        *events.borrow(),
        vec![
            "mount:home",
            "drop:home",
            "mount:settings",
            "drop:settings",
            "mount:about"
        ]
    );
}

#[test]
// 验证 BoxWidget 的 min/max/fill 约束正确夹紧尺寸.
fn box_min_max_fill_clamping() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut min_h = rt.enter(|| create_signal(24.0_f64));

    let mut tree = mount_root_view(&rt, &patches, move || {
        column()
            .gap(4.0)
            .child(
                row()
                    .min_height(min_h)
                    .min_width(80.0)
                    .max_width(120.0)
                    .child(container().size(30.0, 12.0)),
            )
            .child(container().fill_width().max_width(150.0).height(10.0))
    });

    tree.layout(vp());
    let col_id = tree.children(tree.root_id()).expect("root")[0];
    let items = tree.children(col_id).expect("col").to_vec();

    // 首个 row 子项仅 30x12, 受 min_width(80) 与 min_height(24) 抬升至 80x24.
    assert_eq!(tree.rect(items[0]), Some(Rect::new(0.0, 0.0, 80.0, 24.0)));
    // 第二个 container 使用 fill_width() + max_width(150) 在 200 视口下精确为 150x10.
    assert_eq!(tree.rect(items[1]), Some(Rect::new(0.0, 28.0, 150.0, 38.0)));

    // 响应式修改 min_height -> 标 LAYOUT | PAINT 并更新高度.
    rt.batch(|| min_h.set(36.0));
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::LAYOUT | DirtyFlags::PAINT));
    tree.layout(vp());
    assert_eq!(tree.rect(items[0]), Some(Rect::new(0.0, 0.0, 80.0, 36.0)));
}

#[test]
// 验证响应式 opacity 与 visible 仅标 PAINT 且保持布局占位不变.
fn reactive_opacity_and_visible() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut alpha = rt.enter(|| create_signal(1.0_f32));
    let mut shown = rt.enter(|| create_signal(true));
    let clicks = Rc::new(Cell::new(0_usize));
    let clicks_cb = Rc::clone(&clicks);

    let mut tree = mount_root_view(&rt, &patches, move || {
        row()
            .child(
                button(container().size(20.0, 20.0))
                    .size(40.0, 30.0)
                    .on_click(move || clicks_cb.set(clicks_cb.get() + 1))
                    .visible(shown)
                    .opacity(alpha),
            )
            .child(container().size(20.0, 20.0))
    });

    let win = WindowId::new(1);
    tree.layout(vp());
    let row_id = tree.children(tree.root_id()).expect("root")[0];
    let sibling = tree.children(row_id).expect("row")[1];
    let sibling_rect_before = tree.rect(sibling);

    // 切换 opacity 与 visible 均仅标 PAINT, 绝不标 LAYOUT.
    rt.batch(|| {
        alpha.set(0.5);
        shown.set(false);
    });
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

    // 隐藏后兄弟节点占位纹丝不动 (零 Layout Shift), 且隐藏按钮不可点击.
    tree.layout(vp());
    assert_eq!(tree.rect(sibling), sibling_rect_before);

    let mut commands = Vec::new();
    for ev in [
        PlatformEvent::PointerDown {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(20.0, 15.0),
            modifiers: Modifiers::default(),
        },
        PlatformEvent::PointerUp {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(20.0, 15.0),
            modifiers: Modifiers::default(),
        },
    ] {
        rt.batch(|| {
            tree.dispatch_event(win, vp(), &ev, &mut commands);
        });
    }
    assert_eq!(clicks.get(), 0);
}

#[test]
// 验证容器按下期间窗口失焦时重置按压态并触发 on_press(false).
fn container_blur_clears_press() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let press_events = Rc::new(RefCell::new(Vec::<bool>::new()));
    let log = Rc::clone(&press_events);

    let mut tree = mount_root_view(&rt, &patches, move || {
        container()
            .size(80.0, 40.0)
            .focusable(true)
            .on_press(move |pressed| log.borrow_mut().push(pressed))
    });

    let win = WindowId::new(1);
    tree.layout(vp());
    let mut commands = Vec::new();

    let down = PlatformEvent::PointerDown {
        window: win,
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(20.0, 20.0),
        modifiers: Modifiers::default(),
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &down, &mut commands));
    assert_eq!(*press_events.borrow(), vec![true]);

    // 窗口失焦 (例如 Alt-Tab) 应自动触发 on_press(false) 清除按压残留态.
    let blur = PlatformEvent::WindowFocused {
        window: win,
        focused: false,
    };
    rt.batch(|| tree.dispatch_event(win, vp(), &blur, &mut commands));
    assert_eq!(*press_events.borrow(), vec![true, false]);
}

#[test]
// 验证 Show/Match 槽位透传内部 Expanded 的 flex 权重.
fn control_flow_forwards_flex() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let visible = rt.enter(|| create_signal(true));

    let mut tree = mount_root_view(&rt, &patches, move || {
        row().child(container().size(50.0, 20.0)).child(show(
            move || visible.get(),
            || container().height(20.0).expanded(1.0),
        ))
    });

    // 视口宽度 200px, 固定子项 50px -> Show 内部的 Expanded(1.0) 应透传权重并占满剩余 150px.
    tree.layout(vp());
    let row_id = tree.children(tree.root_id()).expect("root")[0];
    let slot_id = tree.children(row_id).expect("row")[1];
    assert_eq!(tree.rect(slot_id).expect("slot").width(), 150.0);
}

#[test]
// 验证带响应式属性的容器/标签挂载首帧零冗余补丁, 且 ForEach 保留 gap 配置.
fn zero_initial_patches_and_for_each_gap() {
    use opale_core::UiTree;

    use opale_view::mount::MountCx;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_sys = shared_text_system(NoopTextSystem::new());
    let bg = rt.enter(|| create_signal(Color::from_rgb8(10, 20, 30)));
    let width = rt.enter(|| create_signal(120.0_f64));
    let title = rt.enter(|| create_signal("Hello".to_owned()));
    let font_size = rt.enter(|| create_signal(16.0_f32));

    let mut tree = UiTree::new(opale_core::widget::Flex::column());
    let root = tree.root_id();
    let root_scope = rt.root_scope();
    rt.batch(|| {
        root_scope.run(|| {
            let view = container()
                .width(width)
                .background(bg)
                .rounded(move || 8.0)
                .child(label(title).font_size(font_size));
            let mut cx = MountCx::new(&mut tree, root_scope, Rc::clone(&patches), text_sys);
            let child = view.mount(&mut cx);
            tree.set_children(root, vec![child]);
        });
    });

    // 响应式 BoxStyle 与 Label 均在挂载前用 untracked 预填初值, 首次挂载不得排入冗余 UpdateWidget 补丁.
    assert!(
        patches.borrow().is_empty(),
        "expected zero initial patches, got {}",
        patches.borrow().len()
    );

    // 验证 ForEach 先 .gap(10.0) 再 .horizontal() 不会丢弃已设间距.
    let items = rt.enter(|| create_signal(vec![1_u32, 2]));
    let mut fe_tree = mount_root_view(&rt, &patches, move || {
        for_each(
            move || items.get(),
            |&x| x,
            |_| container().size(20.0, 10.0),
        )
        .gap(10.0)
        .horizontal()
    });
    fe_tree.layout(vp());
    let fe_id = fe_tree.children(fe_tree.root_id()).expect("root")[0];
    let kids = fe_tree.children(fe_id).expect("for_each");
    assert_eq!(fe_tree.rect(kids[0]).expect("first").x0, 0.0);
    assert_eq!(fe_tree.rect(kids[1]).expect("second").x0, 30.0);
}

#[test]
// 验证 Wrap 折行布局, 四角独立圆角与主题化 LinearGradient 仅 PAINT 热切.
fn wrap_radii_and_themed_gradient() {
    use opale_scene::{Brush, DrawOp, RoundedRectRadii, Scene};
    use opale_theme::{ColorToken, LinearGradient};

    use opale_view::theme::use_theme_controller;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    let mut tree = mount_root_view(&rt, &patches, || {
        column()
            .width(100.0)
            .child(
                wrap()
                    .spacing(10.0)
                    .child(container().size(45.0, 20.0))
                    .child(container().size(45.0, 20.0))
                    .child(container().size(45.0, 20.0)),
            )
            .child(
                container()
                    .size(80.0, 30.0)
                    .rounded_radii(RoundedRectRadii::new(12.0, 4.0, 8.0, 0.0))
                    .gradient(LinearGradient::horizontal(
                        ColorToken::Primary,
                        ColorToken::Success,
                    ))
                    .clip_rounded_radii(RoundedRectRadii::new(12.0, 4.0, 8.0, 0.0)),
            )
    });

    let v = Viewport::new(PhysicalSize::new(100, 120), 1.0);
    tree.layout(v);

    // 验证 Wrap 第三个子项折行到第二行 (y = 30.0).
    let col_box = tree.children(tree.root_id()).expect("root")[0];
    let col_id = tree.children(col_box).expect("box")[0];
    let wrap_id = tree.children(col_id).expect("col")[0];
    let wrap_kids = tree.children(wrap_id).expect("wrap");
    assert_eq!(wrap_kids.len(), 3);
    assert_eq!(tree.rect(wrap_kids[0]).expect("k0").y0, 0.0);
    assert_eq!(tree.rect(wrap_kids[2]).expect("k2").y0, 30.0);

    // 验证 Gradient 产生 Brush::Gradient, 且主题热切仅标 PAINT.
    let mut scene = Scene::new();
    tree.paint(&mut scene);
    let mut found_gradient = false;
    let mut stack = vec![scene.as_fragment().clone()];
    while let Some(frag) = stack.pop() {
        for op in frag.ops() {
            match op {
                DrawOp::FillRoundedRect {
                    brush: Brush::Gradient(_),
                    ..
                } => found_gradient = true,
                DrawOp::IncludeFragment { fragment, .. } => stack.push((**fragment).clone()),
                _ => {}
            }
        }
    }
    assert!(
        found_gradient,
        "expected FillRoundedRect with Brush::Gradient"
    );

    rt.batch(|| use_theme_controller().toggle());
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));
}

#[test]
// 验证非有限边框宽度 (如 INFINITY) 被归零且不发出描边原语.
fn border_sanitizes_non_finite() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut tree = mount_root_view(&rt, &patches, || {
        container()
            .size(60.0, 40.0)
            .border(f64::INFINITY, Color::WHITE)
    });
    tree.layout(vp());
    let mut scene = opale_scene::Scene::new();
    tree.paint(&mut scene);

    let mut ops = Vec::new();
    collect_leaf_draw_ops(scene.ops(), &mut ops);
    assert!(
        !ops.iter()
            .any(|op| matches!(op, opale_scene::DrawOp::StrokeRoundedRect { .. })),
        "infinite border width must sanitize to 0.0 and emit no stroke"
    );
}
