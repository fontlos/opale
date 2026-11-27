use std::cell::{Cell, RefCell};
use std::rc::Rc;

use opale_core::{DirtyFlags, PatchQueue, PhysicalSize, Rect, Viewport};
use opale_reactive::{ReactiveRuntime, create_signal, on_cleanup};
use opale_scene::{Color, hex};

use super::*;
use crate::mount::{View, drain_patches_until_quiescent, mount_root_view};

fn vp() -> Viewport {
    Viewport::new(PhysicalSize::new(200, 100), 1.0)
}

#[test]
fn reactive_background_updates_only_paint_facet_without_dirtying_layout() {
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
            .child(rect().size(40.0, 40.0))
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
fn unstyled_flex_creates_single_node_while_styled_flex_wraps_with_box() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    // 无盒样式: RootHost + Flex + 2 rect = 4 个节点 (零多余包装).
    let plain_tree = mount_root_view(&rt, &patches, || {
        row()
            .gap(8.0)
            .child(rect().size(10.0, 10.0))
            .child(rect().size(10.0, 10.0))
    });
    assert_eq!(plain_tree.len(), 4);

    // 带背景/内边距 (同时验证 .children 直接接收迭代器): RootHost + ContainerWidget + Flex + 2 rect = 5 个节点.
    let styled_tree = mount_root_view(&rt, &patches, || {
        row()
            .gap(8.0)
            .padding(12.0)
            .background(hex(0x1e1e2e))
            .children((0..2).map(|_| rect().size(10.0, 10.0)))
    });
    assert_eq!(styled_tree.len(), 5);
}

#[test]
fn show_mounts_unmounts_and_disposes_implicit_branch_scope_cleanly() {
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
                rect().size(20.0, 20.0)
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
fn for_each_reuses_surviving_nodes_and_disposes_implicit_item_scopes() {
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
                rect().size(16.0, 16.0)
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
fn view_ext_modifiers_and_option_view_layout_cleanly() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    let mut tree = mount_root_view(&rt, &patches, || {
        let maybe_none: Option<Container> = None;
        let maybe_some = Some(rect().size(20.0, 20.0));
        row()
            .child(maybe_none)
            .child(maybe_some.margin((10.0, 5.0)))
            .child(rect().size(30.0, 10.0).clip().centered().expanded(1.0))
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
fn show_fallback_swaps_branches_and_disposes_each_scope() {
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
                rect().size(40.0, 20.0)
            },
        )
        .fallback(move || {
            let l = Rc::clone(&log_else);
            l.borrow_mut().push("mount:else");
            let c = Rc::clone(&log_else);
            on_cleanup(move || c.borrow_mut().push("drop:else"));
            rect().size(20.0, 20.0)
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
fn match_view_deduplicates_equal_keys_and_disposes_previous_arm_scope() {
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
                        rect().size(10.0, 10.0).into_any()
                    }
                    Tab::Settings => {
                        l.borrow_mut().push("mount:settings");
                        let c = Rc::clone(&log);
                        on_cleanup(move || c.borrow_mut().push("drop:settings"));
                        row().child(rect().size(10.0, 10.0)).into_any()
                    }
                    Tab::About => {
                        l.borrow_mut().push("mount:about");
                        let c = Rc::clone(&log);
                        on_cleanup(move || c.borrow_mut().push("drop:about"));
                        rect().size(30.0, 10.0).into_any()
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
