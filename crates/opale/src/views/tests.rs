use std::cell::{Cell, RefCell};
use std::rc::Rc;

use opale_core::{DirtyFlags, NodeId, PatchQueue, PhysicalSize, Viewport};
use opale_reactive::ReactiveRuntime;
use opale_scene::Color;

use super::*;
use crate::view::{MountCx, View, drain_patches_until_quiescent, mount_root_view};

fn vp() -> Viewport {
    Viewport::new(PhysicalSize::new(200, 100), 1.0)
}

#[test]
fn reactive_background_updates_only_paint_facet_without_dirtying_layout() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let active = rt.enter(|| rt.root_scope().signal(false));

    let mut tree = mount_root_view(&rt, &patches, |_| {
        container(rect().size(40.0, 40.0)).background(move || {
            if active.get() {
                Color::from_rgb8(255, 0, 0)
            } else {
                Color::from_rgb8(0, 0, 255)
            }
        })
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
fn show_mounts_unmounts_and_disposes_branch_scope_cleanly() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let visible = rt.enter(|| rt.root_scope().signal(true));
    let cleanups = Rc::new(Cell::new(0usize));

    let cleanups_ref = Rc::clone(&cleanups);
    let mut tree = mount_root_view(&rt, &patches, |_| {
        show(
            move || visible.get(),
            move || {
                let c = Rc::clone(&cleanups_ref);
                CleanupProbe { on_cleanup: c }
            },
        )
    });

    // RootHost + SlotWidget + CleanupProbe = 3 nodes.
    assert_eq!(tree.len(), 3);
    assert_eq!(cleanups.get(), 0);

    rt.batch(|| visible.set(false));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(tree.len(), 2);
    assert_eq!(cleanups.get(), 1);

    // 再次切回 true 重新挂载新分支.
    rt.batch(|| visible.set(true));
    drain_patches_until_quiescent(&rt, &mut tree, &patches);
    assert_eq!(tree.len(), 3);
    assert_eq!(cleanups.get(), 1);
}

struct CleanupProbe {
    on_cleanup: Rc<Cell<usize>>,
}

impl View for CleanupProbe {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let c = self.on_cleanup;
        cx.scope().on_cleanup(move || c.set(c.get() + 1));
        rect().size(20.0, 20.0).mount(cx)
    }
}

#[test]
fn for_each_reuses_surviving_nodes_and_disposes_removed_keys() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let items = rt.enter(|| rt.root_scope().signal(vec![1u32, 2, 3]));
    let disposed = Rc::new(RefCell::new(Vec::<u32>::new()));

    let disposed_ref = Rc::clone(&disposed);
    let mut tree = mount_root_view(&rt, &patches, |_| {
        for_each(
            move || items.get(),
            |&id| id,
            move |id| KeyedProbe {
                id,
                disposed: Rc::clone(&disposed_ref),
            },
        )
        .horizontal()
        .gap(4.0)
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

struct KeyedProbe {
    id: u32,
    disposed: Rc<RefCell<Vec<u32>>>,
}

impl View for KeyedProbe {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let log = self.disposed;
        let id = self.id;
        cx.scope().on_cleanup(move || log.borrow_mut().push(id));
        rect().size(16.0, 16.0).mount(cx)
    }
}
