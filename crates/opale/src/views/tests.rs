use std::cell::{Cell, RefCell};
use std::rc::Rc;

use opale_core::{DirtyFlags, PatchQueue, PhysicalSize, Rect, Viewport};
use opale_reactive::{ReactiveRuntime, create_signal, on_cleanup};
use opale_scene::{Color, hex};

use super::*;
use crate::mount::{drain_patches_until_quiescent, mount_root_view};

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

    // 带背景/内边距: RootHost + ContainerWidget + Flex + 2 rect = 5 个节点.
    let styled_tree = mount_root_view(&rt, &patches, || {
        row()
            .gap(8.0)
            .padding(12.0)
            .background(hex(0x1e1e2e))
            .children((rect().size(10.0, 10.0), rect().size(10.0, 10.0)))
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
