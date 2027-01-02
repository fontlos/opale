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
use opale_platform::{HostCommand, PlatformEvent, Point, Rect, Viewport, WindowId};
use opale_reactive::{ReactiveRuntime, create_signal, on_cleanup};
use opale_scene::color::{Color, hex};
use opale_text::{FontFamily, NoopTextSystem};
use opale_text_parley::ParleyTextSystem;

use super::*;
use crate::mount::{
    SharedTextSystem, View, drain_patches_until_quiescent, mount_root_view,
    mount_root_view_with_text, shared_text_system,
};

// 构造纯内存确定性 ASCII TrueType 字体 ("OpaleTest", 1000 UPEM, 可见字符 600 宽), 无 OS 系统字体依赖.
fn build_deterministic_text_system() -> SharedTextSystem {
    const NUM_GLYPHS: u16 = 96;

    let mut head = Vec::with_capacity(54);
    head.extend_from_slice(&1u16.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes());
    head.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    head.extend_from_slice(&0u32.to_be_bytes());
    head.extend_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes());
    head.extend_from_slice(&1000u16.to_be_bytes());
    head.extend_from_slice(&0i64.to_be_bytes());
    head.extend_from_slice(&0i64.to_be_bytes());
    head.extend_from_slice(&0i16.to_be_bytes());
    head.extend_from_slice(&(-200i16).to_be_bytes());
    head.extend_from_slice(&600i16.to_be_bytes());
    head.extend_from_slice(&800i16.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes());
    head.extend_from_slice(&8u16.to_be_bytes());
    head.extend_from_slice(&2i16.to_be_bytes());
    head.extend_from_slice(&1i16.to_be_bytes());
    head.extend_from_slice(&0i16.to_be_bytes());

    let mut hhea = Vec::with_capacity(36);
    hhea.extend_from_slice(&1u16.to_be_bytes());
    hhea.extend_from_slice(&0u16.to_be_bytes());
    hhea.extend_from_slice(&800i16.to_be_bytes());
    hhea.extend_from_slice(&(-200i16).to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&600u16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&550i16.to_be_bytes());
    hhea.extend_from_slice(&1i16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&[0u8; 8]);
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&NUM_GLYPHS.to_be_bytes());

    let mut maxp = Vec::with_capacity(32);
    maxp.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    maxp.extend_from_slice(&NUM_GLYPHS.to_be_bytes());
    maxp.extend_from_slice(&4u16.to_be_bytes());
    maxp.extend_from_slice(&1u16.to_be_bytes());
    maxp.extend_from_slice(&[0u8; 22]);

    let mut os2 = Vec::with_capacity(78);
    os2.extend_from_slice(&0u16.to_be_bytes());
    os2.extend_from_slice(&600i16.to_be_bytes());
    os2.extend_from_slice(&400u16.to_be_bytes());
    os2.extend_from_slice(&5u16.to_be_bytes());
    os2.extend_from_slice(&0u16.to_be_bytes());
    os2.extend_from_slice(&[0u8; 20]);
    os2.extend_from_slice(&0i16.to_be_bytes());
    os2.extend_from_slice(&[0u8; 10]);
    os2.extend_from_slice(&[0u8; 16]);
    os2.extend_from_slice(b"OPAL");
    os2.extend_from_slice(&0x0040u16.to_be_bytes());
    os2.extend_from_slice(&0x0020u16.to_be_bytes());
    os2.extend_from_slice(&0x007Eu16.to_be_bytes());
    os2.extend_from_slice(&800i16.to_be_bytes());
    os2.extend_from_slice(&(-200i16).to_be_bytes());
    os2.extend_from_slice(&0i16.to_be_bytes());
    os2.extend_from_slice(&800u16.to_be_bytes());
    os2.extend_from_slice(&200u16.to_be_bytes());

    let mut square = Vec::with_capacity(36);
    square.extend_from_slice(&1i16.to_be_bytes());
    square.extend_from_slice(&50i16.to_be_bytes());
    square.extend_from_slice(&0i16.to_be_bytes());
    square.extend_from_slice(&550i16.to_be_bytes());
    square.extend_from_slice(&700i16.to_be_bytes());
    square.extend_from_slice(&3u16.to_be_bytes());
    square.extend_from_slice(&0u16.to_be_bytes());
    square.extend_from_slice(&[0x01, 0x01, 0x01, 0x01]);
    for dx in [50i16, 0, 500, 0] {
        square.extend_from_slice(&dx.to_be_bytes());
    }
    for dy in [0i16, 700, 0, -700] {
        square.extend_from_slice(&dy.to_be_bytes());
    }
    while !square.len().is_multiple_of(4) {
        square.push(0);
    }

    let mut hmtx = Vec::with_capacity(usize::from(NUM_GLYPHS) * 4);
    let mut glyf = Vec::new();
    let mut loca = Vec::with_capacity((usize::from(NUM_GLYPHS) + 1) * 4);
    for gid in 0..NUM_GLYPHS {
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        match gid {
            0 | 1 => {
                hmtx.extend_from_slice(&500u16.to_be_bytes());
                hmtx.extend_from_slice(&0i16.to_be_bytes());
            }
            _ => {
                hmtx.extend_from_slice(&600u16.to_be_bytes());
                hmtx.extend_from_slice(&50i16.to_be_bytes());
                glyf.extend_from_slice(&square);
            }
        }
    }
    loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());

    let mut subtable = Vec::new();
    subtable.extend_from_slice(&4u16.to_be_bytes());
    let len_pos = subtable.len();
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&4u16.to_be_bytes());
    subtable.extend_from_slice(&4u16.to_be_bytes());
    subtable.extend_from_slice(&1u16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&0x007Eu16.to_be_bytes());
    subtable.extend_from_slice(&0xFFFFu16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&0x0020u16.to_be_bytes());
    subtable.extend_from_slice(&0xFFFFu16.to_be_bytes());
    subtable.extend_from_slice(&(-0x1Fi16).to_be_bytes());
    subtable.extend_from_slice(&1i16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    let sub_len = (subtable.len() as u16).to_be_bytes();
    subtable[len_pos..len_pos + 2].copy_from_slice(&sub_len);

    let mut cmap = Vec::new();
    cmap.extend_from_slice(&0u16.to_be_bytes());
    cmap.extend_from_slice(&1u16.to_be_bytes());
    cmap.extend_from_slice(&3u16.to_be_bytes());
    cmap.extend_from_slice(&1u16.to_be_bytes());
    cmap.extend_from_slice(&12u32.to_be_bytes());
    cmap.extend_from_slice(&subtable);

    let family_utf16: Vec<u8> = "OpaleTest"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    let sub_utf16: Vec<u8> = "Regular"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    let records = [(1u16, &family_utf16), (2u16, &sub_utf16)];
    let string_offset = 6u16 + (records.len() as u16) * 12;

    let mut name = Vec::new();
    name.extend_from_slice(&0u16.to_be_bytes());
    name.extend_from_slice(&(records.len() as u16).to_be_bytes());
    name.extend_from_slice(&string_offset.to_be_bytes());
    let mut cur_off = 0u16;
    for (name_id, bytes) in &records {
        name.extend_from_slice(&3u16.to_be_bytes());
        name.extend_from_slice(&1u16.to_be_bytes());
        name.extend_from_slice(&0x0409u16.to_be_bytes());
        name.extend_from_slice(&name_id.to_be_bytes());
        name.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        name.extend_from_slice(&cur_off.to_be_bytes());
        cur_off += bytes.len() as u16;
    }
    for (_, bytes) in &records {
        name.extend_from_slice(bytes);
    }

    let mut post = Vec::with_capacity(32);
    post.extend_from_slice(&0x0003_0000u32.to_be_bytes());
    post.extend_from_slice(&[0u8; 28]);

    let tables: [([u8; 4], &[u8]); 10] = [
        (*b"OS/2", &os2),
        (*b"cmap", &cmap),
        (*b"glyf", &glyf),
        (*b"head", &head),
        (*b"hhea", &hhea),
        (*b"hmtx", &hmtx),
        (*b"loca", &loca),
        (*b"maxp", &maxp),
        (*b"name", &name),
        (*b"post", &post),
    ];

    let num_tables = tables.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&128u16.to_be_bytes());
    out.extend_from_slice(&3u16.to_be_bytes());
    out.extend_from_slice(&32u16.to_be_bytes());

    let mut offset = 12u32 + u32::from(num_tables) * 16;
    for (tag, data) in &tables {
        let len = data.len() as u32;
        out.extend_from_slice(tag);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&offset.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
        offset += (len + 3) & !3;
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }

    let mut system = ParleyTextSystem::empty();
    let count = system.register_font_bytes(out);
    assert!(count >= 1);
    shared_text_system(system)
}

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
fn unstyled_flex_creates_single_node_while_styled_flex_wraps_with_box() {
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
fn view_ext_modifiers_and_option_view_layout_cleanly() {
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
fn label_color_update_dirties_only_paint_while_text_update_dirties_layout_and_semantics() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text = build_deterministic_text_system();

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

    // 触发一次 layout 确认缓存完全命中 (shape_count 仍为 1).
    tree.layout(vp());
    let mut inspect_shapes = PatchQueue::new();
    let recorded_shapes = Rc::new(Cell::new(0_usize));
    let recorded_ref = Rc::clone(&recorded_shapes);
    inspect_shapes.update_widget(label_id, DirtyFlags::NONE, move |w| {
        if let Some(lw) = w
            .as_any_mut()
            .and_then(|a| a.downcast_mut::<label::LabelWidget>())
        {
            recorded_ref.set(lw.shape_count());
        }
    });
    tree.apply_patches(&mut inspect_shapes);
    assert_eq!(recorded_shapes.get(), 1);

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

fn press_key(window: WindowId, logical_key: LogicalKey, text: Option<&str>) -> PlatformEvent {
    PlatformEvent::KeyInput {
        window,
        event: KeyEvent {
            logical_key,
            physical_key: PhysicalKey::Unidentified(0),
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: text.map(ToOwned::to_owned),
        },
    }
}

#[test]
fn text_input_focus_keyboard_editing_and_click_outside_blur() {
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
fn text_input_ime_preedit_commit_utf8_backspace_and_blur_cleanup() {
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
fn box_min_max_and_fill_constraints_clamp_layout_cleanly() {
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
fn reactive_opacity_and_visible_dirty_only_paint_and_preserve_layout() {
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
fn text_input_skips_redundant_sync_patches_and_clears_preedit_on_click() {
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
fn container_clears_pressed_state_on_window_blur() {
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
fn theme_provider_hot_swaps_paint_only_and_supports_nested_overrides() {
    use opale_reactive::create_effect;

    use crate::theme::{ControlState, Theme, theme_provider, use_theme};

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
fn reactive_disabled_and_clip_rounded_modifiers_preserve_layout_and_block_interaction() {
    use opale_core::UiTree;
    use opale_reactive::create_effect;

    use crate::theme::use_disabled;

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
fn button_supports_keyboard_enter_space_and_focus_ring() {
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
fn theme_controller_toggles_root_theme_paint_only_without_theme_provider() {
    use crate::theme::{ThemeMode, use_theme, use_theme_controller};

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

fn collect_leaf_draw_ops(ops: &[opale_scene::DrawOp], out: &mut Vec<opale_scene::DrawOp>) {
    for op in ops {
        if let opale_scene::DrawOp::IncludeFragment { fragment, .. } = op {
            collect_leaf_draw_ops(fragment.ops(), out);
        } else {
            out.push(op.clone());
        }
    }
}

#[test]
fn primary_focus_ring_contrasts_fill_and_disabled_buttons_use_muted_surface() {
    use opale_platform::event::KeyEvent;
    use opale_scene::{Brush, DrawOp, Scene};

    use crate::theme::Theme;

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
fn disabled_text_input_suppresses_focus_visuals_and_keystroke_is_paint_only() {
    use opale_scene::{Brush, DrawOp, Scene};

    use crate::theme::Theme;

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
fn theme_memo_shared_controller_zero_disabled_wrapper_and_zero_initial_patches() {
    use crate::mount::MountCx;
    use crate::theme::{Theme, theme_provider, use_theme, use_theme_controller};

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
fn reactive_shadow_updates_paint_only_on_theme_switch() {
    use opale_scene::{BoxShadow, DrawOp, Scene};

    use crate::theme::{Theme, use_theme, use_theme_controller};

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
fn button_drag_outside_cancels_click_repeat_keys_ignored_and_foreground_propagates() {
    use opale_scene::{Brush, DrawOp, Scene};

    use crate::theme::Theme;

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
fn text_input_horizontal_scroll_and_multibyte_utf8_navigation() {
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
fn show_and_match_slot_widget_forward_expanded_flex_factor() {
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
fn styled_container_and_label_emit_zero_redundant_initial_patches_and_for_each_preserves_gap() {
    use opale_core::UiTree;

    use crate::mount::MountCx;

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
fn color_token_elevation_and_theme_override_hot_swap_with_zero_widget_effects() {
    use opale_scene::{Brush, DrawOp, Scene};

    use crate::theme::{ColorToken, Elevation, Theme, theme_override, use_theme_controller};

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
fn theme_controller_update_distinguishes_layout_metrics_from_paint_only_changes() {
    use crate::theme::use_theme_controller;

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

#[test]
fn scroll_view_wheel_clamping_hit_test_shift_and_scrollbar_drag_intercept() {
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
fn nested_scroll_views_bubble_at_edge_and_horizontal_shift_wheel_scrolls_x() {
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
fn checkbox_and_switch_handle_click_keyboard_external_signal_semantics_and_disabled() {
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
fn slider_supports_pointer_drag_step_quantization_keyboard_navigation_and_external_sync() {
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
fn text_input_supports_keyboard_selection_word_editing_drag_and_selection_paint() {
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
fn text_area_supports_multiline_enter_vertical_nav_home_end_scroll_and_selection() {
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
fn wrap_rounded_radii_and_themed_gradient_work_with_paint_only_theme_swap() {
    use opale_scene::{Brush, DrawOp, RoundedRectRadii, Scene};
    use opale_theme::{ColorToken, LinearGradient};

    use crate::theme::use_theme_controller;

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
