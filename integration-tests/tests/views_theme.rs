//! Scoped zero-effect theme provider, override, controller, token, and disabled modifier tests.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use opale_core::PatchQueue;
use opale_core::tree::DirtyFlags;
use opale_platform::event::{Modifiers, PointerButton, PointerId, PointerType};
use opale_platform::{PlatformEvent, Point, WindowId};
use opale_reactive::{ReactiveRuntime, create_signal};
use opale_scene::color::hex;
use opale_text::FontFamily;
use opale_view::mount::{
    View, drain_patches_until_quiescent, mount_root_view, mount_root_view_with_text,
};
use opale_view::*;

use integration_tests::{build_deterministic_text_system, collect_leaf_draw_ops, vp};

#[test]
// 验证 theme_provider 仅 PAINT 热切主题并支持嵌套作用域覆写.
fn theme_provider_nested_hot_swap() {
    use opale_reactive::create_effect;

    use opale_view::theme::{ControlState, Theme, theme_provider, use_theme};

    // 验证 ControlState 优先级: Disabled > Active > Hover > Focus > Normal.
    assert_eq!(
        ControlState::resolve(true, true, true, true),
        ControlState::Disabled
    );
    assert_eq!(
        ControlState::resolve(false, true, true, true),
        ControlState::Active
    );
    assert_eq!(
        ControlState::resolve(false, false, true, true),
        ControlState::Hover
    );
    assert_eq!(
        ControlState::resolve(false, false, false, true),
        ControlState::Focus
    );
    assert_eq!(
        ControlState::resolve(false, false, false, false),
        ControlState::Normal
    );

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut root_dark = rt.enter(|| create_signal(true));
    let outer_is_dark = Rc::new(Cell::new(false));
    let inner_is_dark = Rc::new(Cell::new(true));
    let outer_flag = Rc::clone(&outer_is_dark);
    let inner_flag = Rc::clone(&inner_is_dark);

    let mut tree = mount_root_view(&rt, &patches, move || {
        theme_provider(
            move || Theme::for_dark(root_dark.get()),
            move || {
                let outer_t = use_theme();
                let flag = Rc::clone(&outer_flag);
                create_effect(move || flag.set(outer_t.with(|th| th.is_dark)));

                column()
                    .child(
                        container()
                            .size(40.0, 20.0)
                            .background(move || outer_t.with(|th| th.colors.surface)),
                    )
                    .child(theme_provider(Theme::light(), move || {
                        let inner_t = use_theme();
                        let flag = Rc::clone(&inner_flag);
                        create_effect(move || flag.set(inner_t.with(|th| th.is_dark)));
                        container()
                            .size(40.0, 20.0)
                            .background(move || inner_t.with(|th| th.colors.surface))
                    }))
            },
        )
    });

    tree.layout(vp());
    assert!(outer_is_dark.get());
    assert!(!inner_is_dark.get());

    // 切换根主题 Dark -> Light: 仅标 PAINT, 绝不标 LAYOUT; 外层切换为浅色, 内层固定浅色不变.
    rt.batch(|| root_dark.set(false));
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));
    assert!(!outer_is_dark.get());
    assert!(!inner_is_dark.get());
}

#[test]
// 验证响应式 disabled 与 clip_rounded 保留布局并正确阻断子树交互.
fn reactive_disabled_and_clip_rounded() {
    use opale_core::UiTree;
    use opale_reactive::create_effect;

    use opale_view::theme::use_disabled;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut parent_disabled = rt.enter(|| create_signal(false));
    let mut child_disabled = rt.enter(|| create_signal(false));
    let mut clip_radius = rt.enter(|| create_signal(20.0_f64));
    let clicks = Rc::new(Cell::new(0_usize));
    let observed_disabled = Rc::new(Cell::new(false));
    let clicks_cb = Rc::clone(&clicks);
    let obs_cb = Rc::clone(&observed_disabled);

    let mut tree = mount_root_view(&rt, &patches, move || {
        row()
            .child(
                // 内层视图通过 show 延迟在 DisabledView 子作用域内挂载, 读取合并后的 use_disabled().
                show(
                    || true,
                    move || {
                        let eff = use_disabled().expect("disabled context provided");
                        let obs = Rc::clone(&obs_cb);
                        create_effect(move || obs.set(eff.get()));
                        let c = Rc::clone(&clicks_cb);
                        button(container().size(20.0, 20.0))
                            .size(100.0, 100.0)
                            .on_click(move || c.set(c.get() + 1))
                    },
                )
                .clip_rounded(clip_radius)
                .disabled(child_disabled),
            )
            .disabled(parent_disabled)
    });

    let win = WindowId::new(1);
    tree.layout(vp());
    assert!(!observed_disabled.get());

    let click_at = |tree: &mut UiTree, x: f64, y: f64| {
        let mut commands = Vec::new();
        for ev in [
            PlatformEvent::PointerDown {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(x, y),
                modifiers: Modifiers::default(),
            },
            PlatformEvent::PointerUp {
                window: win,
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
                button: PointerButton::Left,
                position: Point::new(x, y),
                modifiers: Modifiers::default(),
            },
        ] {
            rt.batch(|| {
                tree.dispatch_event(win, vp(), &ev, &mut commands);
            });
        }
    };

    // (2, 2) 落在 20px 圆角裁切外 -> 不触发点击; (50, 50) 在内部 -> 触发点击.
    click_at(&mut tree, 2.0, 2.0);
    assert_eq!(clicks.get(), 0);
    click_at(&mut tree, 50.0, 50.0);
    assert_eq!(clicks.get(), 1);

    // 响应式修改圆角半径为 0 -> 仅标 PAINT, (2, 2) 变为可命中.
    rt.batch(|| clip_radius.set(0.0));
    let clip_touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(clip_touched.contains(DirtyFlags::PAINT));
    assert!(!clip_touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));
    click_at(&mut tree, 2.0, 2.0);
    assert_eq!(clicks.get(), 2);

    // 父容器动态禁用 -> 仅标 PAINT | A11Y, use_disabled() 立刻变为 true, 按钮不可点击.
    rt.batch(|| parent_disabled.set(true));
    let dis_touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(dis_touched.contains(DirtyFlags::PAINT | DirtyFlags::A11Y));
    assert!(!dis_touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));
    assert!(observed_disabled.get());
    click_at(&mut tree, 50.0, 50.0);
    assert_eq!(clicks.get(), 2);

    // 子节点同时禁用后再恢复父容器 -> 合并结果仍为禁用; 两者都恢复后重新可点.
    rt.batch(|| child_disabled.set(true));
    let _ = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    rt.batch(|| parent_disabled.set(false));
    let _ = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(observed_disabled.get());
    click_at(&mut tree, 50.0, 50.0);
    assert_eq!(clicks.get(), 2);

    rt.batch(|| child_disabled.set(false));
    let _ = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(!observed_disabled.get());
    click_at(&mut tree, 50.0, 50.0);
    assert_eq!(clicks.get(), 3);
}

#[test]
// 验证根 ThemeController 无需外层 theme_provider 即可 PAINT-only 切换深浅主题.
fn theme_controller_root_toggle() {
    use opale_view::theme::{ThemeMode, use_theme, use_theme_controller};

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    let mut tree = mount_root_view(&rt, &patches, || {
        let theme = use_theme();
        let ctrl = use_theme_controller();
        container()
            .background(move || theme.with(|t| t.colors.backdrop))
            .child(
                button(container().size(20.0, 20.0))
                    .size(80.0, 40.0)
                    .on_click(move || ctrl.toggle()),
            )
    });

    let win = WindowId::new(1);
    tree.layout(vp());

    assert!(rt.enter(|| use_theme().with(|t| t.is_dark)));
    assert_eq!(
        rt.enter(|| use_theme_controller().mode().get()),
        ThemeMode::Dark
    );

    // 点击按钮调用 theme_ctrl.toggle() -> 直接热切根主题为 Light 且仅标 PAINT.
    let mut commands = Vec::new();
    for ev in [
        PlatformEvent::PointerDown {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(20.0, 20.0),
            modifiers: Modifiers::default(),
        },
        PlatformEvent::PointerUp {
            window: win,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(20.0, 20.0),
            modifiers: Modifiers::default(),
        },
    ] {
        rt.batch(|| tree.dispatch_event(win, vp(), &ev, &mut commands));
    }

    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));
    assert!(!rt.enter(|| use_theme().with(|t| t.is_dark)));
    assert_eq!(
        rt.enter(|| use_theme_controller().mode().get()),
        ThemeMode::Light
    );
}

#[test]
// 验证主题 Memo 共享控制器, 静态 disabled(false) 零包装节点与首帧零冗余补丁.
fn theme_memo_and_zero_overhead_disabled() {
    use opale_view::mount::MountCx;
    use opale_view::theme::{Theme, theme_provider, use_theme, use_theme_controller};

    // 1. 在独立 ReactiveRuntime 中先调 use_theme() 再调 use_theme_controller() 必须共享同一底层信号.
    let standalone_rt = ReactiveRuntime::new();
    standalone_rt.enter(|| {
        let theme = use_theme();
        let ctrl = use_theme_controller();
        assert!(theme.with(|t| t.is_dark));
        ctrl.toggle();
        assert!(!theme.with(|t| t.is_dark));
    });

    // 2. theme_provider 响应式闭包由惰性 Memo 驱动, 子视图读取主题时挂载期仅求值 1 次 (消除双求值).
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let evals = Rc::new(Cell::new(0_usize));
    let evals_cb = Rc::clone(&evals);
    let dark = rt.enter(|| create_signal(true));
    let _tree = mount_root_view(&rt, &patches, move || {
        theme_provider(
            move || {
                evals_cb.set(evals_cb.get() + 1);
                Theme::for_dark(dark.get())
            },
            || {
                let theme = use_theme();
                container()
                    .size(10.0, 10.0)
                    .background(move || theme.with(|t| t.colors.surface))
            },
        )
    });
    assert_eq!(evals.get(), 1);

    // 3. 静态 .disabled(false) 零额外 Disabled 包装节点 (整棵树仅 RootHost + Container = 2 节点).
    let rt2 = ReactiveRuntime::new();
    let patches2 = Rc::new(RefCell::new(PatchQueue::new()));
    let tree2 = mount_root_view(&rt2, &patches2, || {
        container().size(10.0, 10.0).disabled(false)
    });
    assert_eq!(tree2.len(), 2);

    // 4. 主题化 Label / TextInput / .disabled(sig) / .clip_rounded(sig) 挂载首帧不投递冗余 UpdateWidget 补丁.
    let rt3 = ReactiveRuntime::new();
    let patches3 = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();
    let mut raw_tree = opale_core::UiTree::new(opale_core::widget::Stack::new());
    rt3.batch(|| {
        let root_scope = rt3.root_scope();
        root_scope.run(|| {
            let _ = use_theme_controller();
            let input_val = create_signal("init".to_owned());
            let dis_sig = create_signal(false);
            let rad_sig = create_signal(8.0_f64);
            let mut cx = MountCx::new(
                &mut raw_tree,
                root_scope,
                Rc::clone(&patches3),
                Rc::clone(&text_system),
            );
            let _ = label("hello").mount(&mut cx);
            let _ = text_input(input_val)
                .disabled(dis_sig)
                .clip_rounded(rad_sig)
                .mount(&mut cx);
        });
    });
    assert!(
        patches3.borrow().is_empty(),
        "initial mount should not enqueue redundant UpdateWidget patches"
    );
}

#[test]
// 验证响应式 shadow 在主题切换时仅标 PAINT 更新.
fn reactive_shadow_theme_swap() {
    use opale_scene::{BoxShadow, DrawOp, Scene};

    use opale_view::theme::{Theme, use_theme, use_theme_controller};

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    let mut tree = mount_root_view(&rt, &patches, || {
        let theme = use_theme();
        container()
            .size(100.0, 60.0)
            .shadow(move || theme.with(|t| BoxShadow::drop(0.0, 12.0, 24.0, t.colors.shadow)))
    });

    tree.layout(vp());
    let mut scene_dark = Scene::new();
    tree.paint(&mut scene_dark);
    let mut dark_ops = Vec::new();
    collect_leaf_draw_ops(scene_dark.ops(), &mut dark_ops);
    let dark_shadow = dark_ops.iter().find_map(|op| match op {
        DrawOp::BoxShadow { shadow, .. } => Some(shadow.color),
        _ => None,
    });
    assert_eq!(dark_shadow, Some(Theme::dark().colors.shadow));

    // 热切换为浅色主题 -> 阴影颜色仅标 PAINT 更新为 Theme::light().colors.shadow.
    rt.batch(|| use_theme_controller().toggle());
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

    let mut scene_light = Scene::new();
    tree.paint(&mut scene_light);
    let mut light_ops = Vec::new();
    collect_leaf_draw_ops(scene_light.ops(), &mut light_ops);
    let light_shadow = light_ops.iter().find_map(|op| match op {
        DrawOp::BoxShadow { shadow, .. } => Some(shadow.color),
        _ => None,
    });
    assert_eq!(light_shadow, Some(Theme::light().colors.shadow));
}

#[test]
// 验证 ColorToken/Elevation 与 theme_override 在零控件 Effect 下热切生效.
fn tokens_and_theme_override_zero_effects() {
    use opale_scene::{Brush, DrawOp, Scene};

    use opale_view::theme::{ColorToken, Elevation, Theme, theme_override, use_theme_controller};

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let custom_primary = hex(0x00cc88);

    // 完全不调用 use_theme() 也不写任何 theme.with(...) 闭包: 纯 Token + Elevation + theme_override!
    let mut tree = mount_root_view(&rt, &patches, move || {
        column()
            .background(ColorToken::Surface)
            .shadow(Elevation::Lg)
            .child(theme_override(
                move |t| {
                    t.colors.primary = custom_primary;
                },
                || button(container().size(20.0, 10.0)).primary().sm(),
            ))
    });

    tree.layout(vp());
    let mut dark_scene = Scene::new();
    tree.paint(&mut dark_scene);
    let mut dark_ops = Vec::new();
    collect_leaf_draw_ops(dark_scene.ops(), &mut dark_ops);

    assert!(dark_ops.iter().any(|op| {
        matches!(
            op,
            DrawOp::FillRect {
                brush: Brush::Solid(c),
                ..
            } if *c == Theme::dark().colors.surface
        )
    }));
    assert!(dark_ops.iter().any(|op| {
        matches!(
            op,
            DrawOp::BoxShadow { shadow, .. } if shadow.color == Theme::dark().shadows.lg.color
        )
    }));
    // theme_override 修改基础 primary 后自动级联到 Primary ButtonTheme.
    assert!(dark_ops.iter().any(|op| {
        matches!(
            op,
            DrawOp::FillRoundedRect {
                brush: Brush::Solid(c),
                ..
            } if *c == custom_primary
        )
    }));

    // 切换全局暗 -> 亮: 仅标 PAINT, 外层 Surface/Elevation 自动变亮, 内层 theme_override 保留 custom_primary.
    rt.batch(|| use_theme_controller().toggle());
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

    let mut light_scene = Scene::new();
    tree.paint(&mut light_scene);
    let mut light_ops = Vec::new();
    collect_leaf_draw_ops(light_scene.ops(), &mut light_ops);

    assert!(light_ops.iter().any(|op| {
        matches!(
            op,
            DrawOp::FillRect {
                brush: Brush::Solid(c),
                ..
            } if *c == Theme::light().colors.surface
        )
    }));
    assert!(light_ops.iter().any(|op| {
        matches!(
            op,
            DrawOp::BoxShadow { shadow, .. } if shadow.color == Theme::light().shadows.lg.color
        )
    }));
    assert!(light_ops.iter().any(|op| {
        matches!(
            op,
            DrawOp::FillRoundedRect {
                brush: Brush::Solid(c),
                ..
            } if *c == custom_primary
        )
    }));
}

#[test]
// 验证 ThemeController::update 精确区分纯绘制变更与影响布局的度量变更.
fn theme_update_paint_vs_layout_diff() {
    use opale_view::theme::use_theme_controller;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();

    let mut tree = mount_root_view_with_text(&rt, &patches, &text_system, || {
        row()
            .child(button(label("OK").family(FontFamily::named("OpaleTest"))).sm())
            .child(button(label("OK").family(FontFamily::named("OpaleTest"))).lg())
    });

    tree.layout(vp());
    let row_id = tree.children(tree.root_id()).expect("root")[0];
    let (sm_id, lg_id) = {
        let kids = tree.children(row_id).expect("row");
        (kids[0], kids[1])
    };
    let sm_rect = tree.rect(sm_id).expect("sm button");
    let lg_rect = tree.rect(lg_id).expect("lg button");
    assert!(sm_rect.height() < lg_rect.height());

    // 修改按钮 padding / min_height -> ThemeDiff.layout = true, 触发 LAYOUT | PAINT 并立即改变按钮尺寸.
    rt.batch(|| {
        use_theme_controller().update(|t| {
            t.components.button.sm.min_height = 52.0;
        });
    });
    let touched = drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert!(touched.contains(DirtyFlags::LAYOUT | DirtyFlags::PAINT));
    tree.layout(vp());
    let updated_sm = tree.rect(sm_id).expect("updated sm button");
    assert_eq!(updated_sm.height(), 52.0);
}
