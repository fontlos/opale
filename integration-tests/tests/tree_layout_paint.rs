//! Retained `UiTree` hit-testing, incremental layout, fragment caching, and transform tests.

use std::cell::RefCell;
use std::rc::Rc;

use kurbo::{Point, Size};
use opale_core::event::UiEvent;
use opale_core::layout::BoxConstraints;
use opale_core::tree::{DirtyFlags, UiTree};
use opale_core::widget::{
    Clip, EventCx, Flex, LayoutCx, Opacity, Padding, Stack, Visibility, Widget,
};
use opale_platform::PlatformEvent;
use opale_platform::event::{ImeEvent, Modifiers, PointerButton, PointerId, PointerType};
use opale_scene::{Color, DrawOp, Scene};

use integration_tests::{Recorder, Rectangle, SizedBox, viewport, win};

#[test]
// 验证逆绘制序 (Z-order) 命中, 裁切剪枝与纯布局容器的命中透传.
fn hit_test_z_order_and_clip() {
    let mut tree = UiTree::new(Stack::new());
    let root = tree.root_id();

    let back = tree
        .add_child(root, Rectangle::new(Color::BLACK).size(100.0, 100.0))
        .expect("root exists");
    let pad = tree
        .add_child(root, Padding::all(20.0))
        .expect("root exists");
    let clip_box = tree.add_child(pad, Clip::new()).expect("pad exists");
    let clip_size = tree
        .add_child(clip_box, SizedBox::exact(30.0, 30.0))
        .expect("clip exists");
    let front = tree
        .add_child(clip_size, Rectangle::new(Color::WHITE).size(60.0, 60.0))
        .expect("sized exists");

    tree.layout(viewport(100, 100));

    // (30, 30) 落在前层裁切区 [20..50, 20..50] 内 -> 命中前层 front.
    assert_eq!(tree.hit_test(Point::new(30.0, 30.0)), Some(front));
    // (5, 5) 落在透明 Padding 空白处 -> 穿透并命中底层 back.
    assert_eq!(tree.hit_test(Point::new(5.0, 5.0)), Some(back));
    // (55, 55) 在 front 原始尺寸外且被 Clip 裁切 -> 穿透命中底层 back.
    assert_eq!(tree.hit_test(Point::new(55.0, 55.0)), Some(back));
}

#[test]
// 验证 Visibility(false) 保留布局占位, 同时跳过绘制, 命中测试与焦点.
fn visibility_hidden_preserves_layout() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let hidden_wrap = tree
        .add_child(tree.root_id(), Visibility::new(false))
        .expect("root exists");
    let hidden_btn = tree
        .add_child(
            hidden_wrap,
            Recorder::new("hidden", Rc::clone(&log))
                .with_size(40.0, 20.0)
                .focusable(),
        )
        .expect("wrap exists");
    let visible_btn = tree
        .add_child(
            tree.root_id(),
            Recorder::new("visible", Rc::clone(&log))
                .with_size(40.0, 20.0)
                .focusable(),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);

    // 隐藏节点依然占据 [0..40, 0..20], 右侧兄弟节点紧随其后位于 [40..80, 0..20].
    assert_eq!(
        tree.rect(hidden_btn),
        Some(kurbo::Rect::new(0.0, 0.0, 40.0, 20.0))
    );
    assert_eq!(
        tree.rect(visible_btn),
        Some(kurbo::Rect::new(40.0, 0.0, 80.0, 20.0))
    );

    // 隐藏节点跳过命中测试与 Tab 焦点遍历.
    assert_eq!(tree.hit_test(Point::new(10.0, 10.0)), None);
    assert_eq!(tree.hit_test(Point::new(50.0, 10.0)), Some(visible_btn));

    let mut commands = Vec::new();
    let focused = tree.move_focus(win(), &vp, true, &mut commands);
    assert_eq!(focused, Some(visible_btn));

    // 隐藏节点不会在 Scene 中产生任何绘制片段.
    let mut scene = Scene::new();
    tree.paint(&mut scene);
    assert!(scene.is_empty());
}

#[test]
// 验证 Opacity 为子片段套用图层透明度, 为 0 时跳过录制.
fn opacity_layer_and_zero_skip() {
    let mut tree = UiTree::new(Opacity::new(0.5));
    let _child = tree
        .add_child(
            tree.root_id(),
            Rectangle::new(Color::WHITE).size(20.0, 20.0),
        )
        .expect("root exists");

    tree.layout(viewport(40, 40));
    let mut scene = Scene::new();
    tree.paint(&mut scene);

    // 根碎片应包含 PushLayer(opacity = 0.5) -> IncludeFragment -> PopLayer.
    let DrawOp::IncludeFragment { fragment, .. } = &scene.ops()[0] else {
        panic!("expected root fragment");
    };
    assert!(matches!(
        fragment.ops(),
        [
            DrawOp::PushLayer { layer, .. },
            DrawOp::IncludeFragment { .. },
            DrawOp::PopLayer
        ] if (layer.opacity - 0.5).abs() < 1e-6
    ));

    // opacity = 0.0 时完全跳过子节点与图层录制.
    let mut zero_tree = UiTree::new(Opacity::new(0.0));
    let _child = zero_tree
        .add_child(
            zero_tree.root_id(),
            Rectangle::new(Color::WHITE).size(20.0, 20.0),
        )
        .expect("root exists");
    zero_tree.layout(viewport(40, 40));
    let mut zero_scene = Scene::new();
    zero_tree.paint(&mut zero_scene);
    assert!(zero_scene.is_empty());
}

#[test]
// 验证 DirtyFlags::TRANSFORM 失效缓存片段并在绘制后清零.
fn transform_dirty_invalidates_fragment() {
    let paint_count = Rc::new(RefCell::new(0_usize));

    struct CountingPaint(Rc<RefCell<usize>>);
    impl Widget for CountingPaint {
        fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            bc.constrain(Size::new(20.0, 20.0))
        }
        fn paint(&mut self, _cx: &mut opale_core::widget::PaintCx<'_>) {
            *self.0.borrow_mut() += 1;
        }
    }

    let mut tree = UiTree::new(Stack::new());
    let leaf = tree
        .add_child(tree.root_id(), CountingPaint(Rc::clone(&paint_count)))
        .expect("root exists");

    tree.layout(viewport(40, 40));
    let mut scene = Scene::new();
    tree.paint(&mut scene);
    assert_eq!(*paint_count.borrow(), 1);

    // 再次绘制命中缓存.
    tree.paint(&mut Scene::new());
    assert_eq!(*paint_count.borrow(), 1);

    // 仅标 TRANSFORM 脏位 -> 必须触发重绘并在绘制后清除 TRANSFORM.
    tree.mark_dirty(leaf, DirtyFlags::TRANSFORM);
    assert!(
        tree.dirty_flags(leaf)
            .expect("leaf live")
            .contains(DirtyFlags::TRANSFORM)
    );
    tree.paint(&mut Scene::new());
    assert_eq!(*paint_count.borrow(), 2);
    assert!(
        !tree
            .dirty_flags(leaf)
            .expect("leaf live")
            .contains(DirtyFlags::TRANSFORM)
    );
}

#[test]
// 验证 Opacity/Visibility/Clip 等透明单子包装器向父 Flex 透传 Expanded 权重.
fn wrappers_forward_flex_factor() {
    use opale_core::widget::Expanded;

    let mut tree = UiTree::new(Flex::row());
    let root = tree.root_id();

    let fixed = tree
        .add_child(root, Rectangle::new(Color::WHITE).size(40.0, 20.0))
        .expect("root exists");
    let clip = tree.add_child(root, Clip::new()).expect("root exists");
    let vis = tree.add_child(clip, Visibility::new(true)).expect("clip");
    let op = tree.add_child(vis, Opacity::new(0.5)).expect("vis");
    let exp = tree.add_child(op, Expanded::new(1.0)).expect("op");
    let inner = tree
        .add_child(exp, Rectangle::new(Color::BLACK))
        .expect("exp");

    tree.layout(viewport(200, 40));

    assert_eq!(tree.rect(fixed).expect("fixed").width(), 40.0);
    // 透传 Expanded(1.0) 后应占满剩余 160px 宽度, 而不是塌缩为 0.
    assert_eq!(tree.rect(inner).expect("inner").width(), 160.0);
}

#[test]
// 验证 Disabled 阻断命中/焦点/IME, 合并有效语义, 保留绘制并透传 flex 权重.
fn disabled_blocks_input_and_merges_semantics() {
    use opale_core::a11y::{Role, Semantics};
    use opale_core::widget::{Disabled, Expanded};

    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let root = tree.root_id();

    let dis_wrap = tree.add_child(root, Disabled::new(false)).expect("root");
    let exp = tree.add_child(dis_wrap, Expanded::new(1.0)).expect("dis");
    let btn = tree
        .add_child(
            exp,
            Recorder::new("btn", Rc::clone(&log))
                .with_size(80.0, 30.0)
                .focusable(),
        )
        .expect("exp");
    let _bg = tree
        .add_child(btn, Rectangle::new(Color::WHITE).size(80.0, 30.0))
        .expect("btn");
    tree.set_semantics(btn, Semantics::new(Role::Button).with_focusable(true));

    let vp = viewport(120, 40);
    tree.layout(vp);
    // Disabled 透传 Expanded(1.0) -> 占满 120px 宽.
    assert_eq!(tree.rect(exp).expect("exp").width(), 120.0);

    let mut commands = Vec::new();
    tree.set_focus(win(), &vp, Some(btn), &mut commands);
    assert_eq!(tree.focused(), Some(btn));
    assert!(!tree.is_node_disabled(btn));

    // 动态禁用祖先 Disabled -> focused() 立即失效, effective_semantics 合并 disabled=true,
    // 命中测试与 Tab 聚焦跳过, 且新事件触发 FocusOut 而不投递 IME, 但依然保留绘制输出.
    let mut queue = opale_core::PatchQueue::new();
    queue.update_widget(dis_wrap, DirtyFlags::PAINT | DirtyFlags::A11Y, |w| {
        if let Some(d) = w.as_any_mut().and_then(|a| a.downcast_mut::<Disabled>()) {
            d.set_disabled(true);
        }
    });
    tree.apply_patches(&mut queue);

    assert!(tree.is_node_disabled(btn));
    assert_eq!(tree.focused(), None);
    assert_eq!(tree.hit_test(Point::new(20.0, 15.0)), None);
    assert_eq!(tree.move_focus(win(), &vp, true, &mut commands), None);

    let eff = tree.effective_semantics(btn).expect("semantics");
    assert!(eff.disabled);
    assert!(!eff.focusable);

    log.borrow_mut().clear();
    let ime = PlatformEvent::Ime {
        window: win(),
        event: ImeEvent::Commit("blocked".to_owned()),
    };
    let handled = tree.dispatch_event(win(), vp, &ime, &mut commands);
    assert!(!handled);
    assert_eq!(*log.borrow(), vec!["btn:focus_out"]);

    // 与 Visibility(false) 不同, Disabled(true) 仍保留子树绘制.
    let mut scene = Scene::new();
    tree.paint(&mut scene);
    assert!(!scene.is_empty());
}

#[test]
// 验证 Clip::rounded 发出圆角裁切图层并在命中测试中精确排除外圆角区域.
fn clip_rounded_paint_and_hit_test() {
    use opale_scene::ClipShape;

    let mut tree = UiTree::new(Stack::new());
    let root = tree.root_id();

    let clip = tree
        .add_child(root, Clip::rounded(20.0))
        .expect("root exists");
    let fill = tree
        .add_child(clip, Rectangle::new(Color::WHITE).size(100.0, 100.0))
        .expect("clip exists");

    tree.layout(viewport(100, 100));

    // (2, 2) 落在左上角半径 20px 圆弧外 (距离圆心 (20, 20) 为 sqrt(324+324) > 20) -> 不可命中.
    assert_eq!(tree.hit_test(Point::new(2.0, 2.0)), None);
    // (98, 98) 落在右下角圆弧外 -> 不可命中.
    assert_eq!(tree.hit_test(Point::new(98.0, 98.0)), None);
    // (10, 10) 距离圆心 (20, 20) 为 sqrt(200) ~= 14.14 <= 20 -> 命中圆角内!
    assert_eq!(tree.hit_test(Point::new(10.0, 10.0)), Some(fill));
    // (50, 50) 中心区域 -> 命中.
    assert_eq!(tree.hit_test(Point::new(50.0, 50.0)), Some(fill));

    // 验证单子节点 Stack 透传转发了 Clip 片段且内部录制了 ClipShape::RoundedRect.
    let mut scene = Scene::new();
    tree.paint(&mut scene);
    let DrawOp::IncludeFragment {
        fragment: clip_frag,
        ..
    } = &scene.ops()[0]
    else {
        panic!("expected forwarded clip fragment");
    };
    assert!(matches!(
        clip_frag.ops(),
        [
            DrawOp::PushLayer { layer, .. },
            DrawOp::IncludeFragment { .. },
            DrawOp::PopLayer
        ] if matches!(layer.clip, ClipShape::RoundedRect(r) if (r.radii().top_left - 20.0).abs() < 1e-6)
    ));
}

#[test]
// 验证增量布局缓存命中时零重排且保留准确世界坐标.
fn cached_layout_preserves_world_origins() {
    let layouts = Rc::new(RefCell::new(0_usize));

    struct CountingLeaf(Rc<RefCell<usize>>);
    impl Widget for CountingLeaf {
        fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            *self.0.borrow_mut() += 1;
            bc.constrain(Size::new(30.0, 20.0))
        }
    }

    let mut tree = UiTree::new(Padding::all(10.0));
    let row = tree
        .add_child(tree.root_id(), Flex::row())
        .expect("root exists");
    let _spacer = tree
        .add_child(row, SizedBox::exact(15.0, 20.0))
        .expect("row exists");
    let leaf = tree
        .add_child(row, CountingLeaf(Rc::clone(&layouts)))
        .expect("row exists");

    let vp = viewport(120, 80);
    tree.layout(vp);
    assert_eq!(*layouts.borrow(), 1);
    assert_eq!(
        tree.rect(leaf),
        Some(kurbo::Rect::new(25.0, 10.0, 55.0, 30.0))
    );

    // 相同视口且无脏位时完全命中缓存, 不触发重算且保持世界坐标不变.
    tree.layout(vp);
    assert_eq!(*layouts.borrow(), 1);
    assert_eq!(
        tree.rect(leaf),
        Some(kurbo::Rect::new(25.0, 10.0, 55.0, 30.0))
    );
}

#[test]
// 验证 remove_subtree 级联清理焦点, 指针捕获与悬停路径中的悬空引用.
fn remove_subtree_clears_interaction_refs() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Stack::new());
    let branch = tree
        .add_child(tree.root_id(), Stack::new())
        .expect("root exists");
    let leaf = tree
        .add_child(
            branch,
            Recorder::new("leaf", Rc::clone(&log))
                .with_size(40.0, 40.0)
                .focusable()
                .capture_on_down(),
        )
        .expect("branch exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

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
    tree.set_focus(win(), &vp, Some(leaf), &mut commands);
    assert_eq!(tree.focused(), Some(leaf));
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), Some(leaf));
    assert!(tree.hovered_path().contains(&leaf));

    // 移除祖先分支应彻底清理焦点, 指针捕获与悬停路径中的悬空 NodeId.
    assert!(tree.remove_subtree(branch));
    assert_eq!(tree.focused(), None);
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), None);
    assert!(!tree.hovered_path().contains(&leaf));
    assert!(!tree.hovered_path().contains(&branch));
}

#[test]
// 验证子节点移位未改尺寸时仅重组父片段, 子节点 SceneFragment 继续 O(1) 复用.
fn child_move_reuses_child_fragment() {
    use std::any::Any;
    use std::cell::Cell;

    use kurbo::Rect;

    use opale_core::PatchQueue;
    use opale_core::widget::PaintCx;

    struct ShiftContainer {
        offset_x: f64,
    }

    impl Widget for ShiftContainer {
        fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            if let Some(child) = cx.child_at(0) {
                let _ = cx.layout_child(child, bc.loosen());
                cx.place_child(child, Point::new(self.offset_x, 0.0));
            }
            bc.max()
        }

        fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
            Some(self)
        }
    }

    struct PaintCounter(Rc<Cell<usize>>);
    impl Widget for PaintCounter {
        fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            bc.constrain(Size::new(20.0, 20.0))
        }

        fn paint(&mut self, cx: &mut PaintCx<'_>) {
            self.0.set(self.0.get() + 1);
            let b = cx.bounds();
            cx.scene().fill_rect(b, Color::WHITE);
        }
    }

    let child_paints = Rc::new(Cell::new(0));
    let mut tree = UiTree::new(ShiftContainer { offset_x: 10.0 });
    let root = tree.root_id();
    let child = tree
        .add_child(root, PaintCounter(Rc::clone(&child_paints)))
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut scene1 = Scene::new();
    tree.paint(&mut scene1);
    assert_eq!(child_paints.get(), 1);
    assert_eq!(tree.rect(child), Some(Rect::new(10.0, 0.0, 30.0, 20.0)));

    // 仅标 LAYOUT 更新子节点位移 (父子尺寸均不变): 父片段必须重组以反映新平移, 子片段保持 O(1) 复用!
    let mut q = PatchQueue::new();
    q.update_widget(root, DirtyFlags::LAYOUT, |w| {
        if let Some(c) = w
            .as_any_mut()
            .and_then(|a| a.downcast_mut::<ShiftContainer>())
        {
            c.offset_x = 40.0;
        }
    });
    tree.apply_patches(&mut q);
    tree.layout(vp);
    assert!(tree.needs_paint());
    assert_eq!(tree.rect(child), Some(Rect::new(40.0, 0.0, 60.0, 20.0)));

    let mut scene2 = Scene::new();
    tree.paint(&mut scene2);
    assert_eq!(child_paints.get(), 1);
    assert_ne!(scene1, scene2);
}

#[test]
// 验证 set_children 去重, 防成环, 拒绝根节点并标脏原父节点.
fn set_children_guards_and_reparenting() {
    let mut tree = UiTree::new(Flex::row());
    let root = tree.root_id();
    let a = tree.add_child(root, Flex::row()).expect("root exists");
    let b = tree.add_child(a, Flex::row()).expect("a exists");
    let c = tree.add_child(root, Flex::row()).expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut scene = Scene::new();
    tree.paint(&mut scene);

    // 1. 去重与拒绝祖先成环 (a 是 b 的祖先, 不得作为 b 的子节点).
    assert!(tree.set_children(b, vec![c, c, a, b, root]));
    assert_eq!(tree.children(b), Some(&[c][..]));
    assert_eq!(tree.parent(c), Some(b));
    // 2. c 从 root 被迁走后, 原父节点 root 必须被标脏.
    assert!(
        tree.dirty_flags(root)
            .expect("root exists")
            .intersects(DirtyFlags::LAYOUT | DirtyFlags::PAINT)
    );
}

#[test]
// 验证 invalidate_subtree 整子树标脏与 PaintCx::is_disabled() 自顶向下透传.
fn invalidate_subtree_and_paint_disabled() {
    use std::cell::Cell;

    use opale_core::PatchQueue;
    use opale_core::widget::{Disabled, PaintCx};

    struct DisabledObserver {
        last_disabled: Rc<Cell<bool>>,
        paints: Rc<Cell<usize>>,
    }

    impl Widget for DisabledObserver {
        fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            bc.constrain(Size::new(20.0, 20.0))
        }

        fn paint(&mut self, cx: &mut PaintCx<'_>) {
            self.last_disabled.set(cx.is_disabled());
            self.paints.set(self.paints.get() + 1);
        }
    }

    let last_disabled = Rc::new(Cell::new(false));
    let paints = Rc::new(Cell::new(0));
    let sibling_paints = Rc::new(Cell::new(0));

    let mut tree = UiTree::new(Flex::row());
    let dis = tree
        .add_child(tree.root_id(), Disabled::new(false))
        .expect("root exists");
    let _child = tree
        .add_child(
            dis,
            DisabledObserver {
                last_disabled: Rc::clone(&last_disabled),
                paints: Rc::clone(&paints),
            },
        )
        .expect("dis exists");
    let _sibling = tree
        .add_child(
            tree.root_id(),
            DisabledObserver {
                last_disabled: Rc::new(Cell::new(false)),
                paints: Rc::clone(&sibling_paints),
            },
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    tree.paint(&mut Scene::new());
    assert!(!last_disabled.get());
    assert_eq!(paints.get(), 1);
    assert_eq!(sibling_paints.get(), 1);

    // 仅失效 dis 子树 (PAINT): 后代收到 is_disabled = true 并重绘, 兄弟子树复用缓存零重绘.
    let mut queue = PatchQueue::new();
    queue.update_widget(dis, DirtyFlags::PAINT | DirtyFlags::A11Y, |w| {
        if let Some(d) = w.as_any_mut().and_then(|a| a.downcast_mut::<Disabled>()) {
            d.set_disabled(true);
        }
    });
    queue.invalidate_subtree(dis, DirtyFlags::PAINT);
    let touched = tree.apply_patches(&mut queue);
    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

    tree.paint(&mut Scene::new());
    assert!(last_disabled.get());
    assert_eq!(paints.get(), 2);
    assert_eq!(sibling_paints.get(), 1);
}

#[test]
// 验证 Widget::child_offset 零重排滚动复用子片段, 同步命中坐标并后置绘制 paint_overlay.
fn child_offset_and_paint_overlay() {
    use std::cell::Cell;

    use kurbo::{Rect, Vec2};
    use opale_platform::event::ScrollDelta;
    use opale_scene::{ClipShape, Color, DrawOp};

    struct ViewportWidget {
        scroll_y: f64,
        overlay_paints: Rc<Cell<usize>>,
    }

    impl Widget for ViewportWidget {
        fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            let size = bc.constrain(Size::new(100.0, 50.0));
            if let Some(child) = cx.child_at(0) {
                cx.layout_child(
                    child,
                    BoxConstraints::new(Size::ZERO, Size::new(100.0, 200.0)),
                );
                cx.place_child(child, Point::ZERO);
            }
            size
        }

        fn clip_shape(&self, bounds: Rect) -> Option<ClipShape> {
            Some(ClipShape::Rect(bounds))
        }

        fn child_offset(&self) -> Vec2 {
            Vec2::new(0.0, -self.scroll_y)
        }

        fn paint_overlay(&mut self, cx: &mut opale_core::widget::PaintCx<'_>) {
            self.overlay_paints.set(self.overlay_paints.get() + 1);
            let bounds = cx.bounds();
            cx.scene().fill_rect(
                Rect::new(bounds.x1 - 4.0, 0.0, bounds.x1, 20.0),
                Color::WHITE,
            );
        }

        fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
            if let UiEvent::Scroll {
                delta: ScrollDelta::Pixels { y, .. },
                ..
            } = event
            {
                self.scroll_y = (self.scroll_y - y).clamp(0.0, 150.0);
                cx.mark_dirty(DirtyFlags::TRANSFORM);
                cx.stop_propagation();
            }
        }
    }

    struct TallChild {
        layouts: Rc<Cell<usize>>,
        paints: Rc<Cell<usize>>,
    }

    impl Widget for TallChild {
        fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            self.layouts.set(self.layouts.get() + 1);
            bc.constrain(Size::new(100.0, 160.0))
        }

        fn paint(&mut self, cx: &mut opale_core::widget::PaintCx<'_>) {
            self.paints.set(self.paints.get() + 1);
            let bounds = cx.bounds();
            cx.scene().fill_rect(bounds, Color::BLACK);
        }
    }

    let child_layouts = Rc::new(Cell::new(0));
    let child_paints = Rc::new(Cell::new(0));
    let overlay_paints = Rc::new(Cell::new(0));

    let mut tree = UiTree::new(Stack::new());
    let scroll_node = tree
        .add_child(
            tree.root_id(),
            ViewportWidget {
                scroll_y: 0.0,
                overlay_paints: Rc::clone(&overlay_paints),
            },
        )
        .expect("root exists");
    let child = tree
        .add_child(
            scroll_node,
            TallChild {
                layouts: Rc::clone(&child_layouts),
                paints: Rc::clone(&child_paints),
            },
        )
        .expect("scroll exists");

    let vp = viewport(100, 50);
    tree.layout(vp);
    let mut scene = Scene::new();
    tree.paint(&mut scene);
    assert_eq!(child_layouts.get(), 1);
    assert_eq!(child_paints.get(), 1);
    assert_eq!(overlay_paints.get(), 1);
    assert_eq!(tree.rect(child), Some(Rect::new(0.0, 0.0, 100.0, 160.0)));
    // 裁切外的点不应命中子节点.
    assert_eq!(tree.hit_test(Point::new(10.0, 80.0)), None);

    // 触发滚轮事件下滚 40px: 仅标 TRANSFORM, 立即同步 world_origin, 且子布局与子绘制缓存 100% 复用.
    let mut commands = Vec::new();
    let scroll_ev = PlatformEvent::Scroll {
        window: win(),
        position: Point::new(10.0, 10.0),
        delta: ScrollDelta::Pixels { x: 0.0, y: -40.0 },
        modifiers: Modifiers::default(),
    };
    assert!(tree.dispatch_event(win(), vp, &scroll_ev, &mut commands));
    assert_eq!(tree.rect(child), Some(Rect::new(0.0, -40.0, 100.0, 120.0)));
    assert_eq!(tree.hit_test(Point::new(10.0, 10.0)), Some(child));

    tree.layout(vp);
    assert_eq!(child_layouts.get(), 1);

    scene.clear();
    tree.paint(&mut scene);
    assert_eq!(child_paints.get(), 1);
    assert_eq!(overlay_paints.get(), 2);

    // 验证覆盖层绘制发生在子片段录制之后 (单子节点 Stack 根直接透传滚动视口片段).
    let scroll_frag = match scene.ops().first() {
        Some(DrawOp::IncludeFragment { fragment, .. }) => fragment,
        other => panic!("expected forwarded scroll fragment, got {other:?}"),
    };
    assert!(
        matches!(scroll_frag.ops().last(), Some(DrawOp::FillRect { .. })),
        "overlay should be recorded after children and clip pop: {:?}",
        scroll_frag.ops()
    );
}

#[test]
// 验证无自绘/无图层的单子节点透明包装器直接透传复用子节点 Arc<SceneFragment>.
fn passthrough_reuses_child_fragment() {
    use std::sync::Arc;

    use opale_core::widget::{Disabled, Expanded, Opacity, Padding, Visibility};

    let mut tree = UiTree::new(Padding::all(0.0));
    let root = tree.root_id();
    let dis = tree.add_child(root, Disabled::new(false)).expect("root");
    let vis = tree.add_child(dis, Visibility::new(true)).expect("dis");
    let op = tree.add_child(vis, Opacity::new(1.0)).expect("vis");
    let exp = tree.add_child(op, Expanded::new(1.0)).expect("op");
    let leaf = tree
        .add_child(exp, Rectangle::new(Color::WHITE).size(40.0, 20.0))
        .expect("exp");

    tree.layout(viewport(100, 100));
    let mut scene = Scene::new();
    tree.paint(&mut scene);

    let leaf_frag = tree.cached_fragment(leaf).expect("leaf painted");
    for ancestor in [exp, op, vis, dis, root] {
        let frag = tree.cached_fragment(ancestor).expect("ancestor painted");
        assert!(
            Arc::ptr_eq(frag, leaf_frag),
            "pass-through wrapper should forward child fragment without extra allocation"
        );
    }
}

#[test]
// 验证裁切容器剔除视口外子节点, 保留外溢视觉区, 且滚动时复用仍在视口内的子片段.
fn clip_culls_offscreen_and_keeps_overflow() {
    use std::cell::Cell;

    use kurbo::{Rect, Vec2};
    use opale_core::layout::EdgeInsets;
    use opale_platform::event::ScrollDelta;
    use opale_scene::ClipShape;

    struct ScrollBox {
        scroll_y: f64,
    }

    impl Widget for ScrollBox {
        fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            let size = bc.constrain(Size::new(100.0, 60.0));
            if let Some(child) = cx.child_at(0) {
                cx.layout_child(
                    child,
                    BoxConstraints::new(Size::ZERO, Size::new(100.0, f64::INFINITY)),
                );
                cx.place_child(child, Point::ZERO);
            }
            size
        }

        fn clip_shape(&self, bounds: Rect) -> Option<ClipShape> {
            Some(ClipShape::Rect(bounds))
        }

        fn child_offset(&self) -> Vec2 {
            Vec2::new(0.0, -self.scroll_y)
        }

        fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
            if let UiEvent::Scroll {
                delta: ScrollDelta::Pixels { y, .. },
                ..
            } = event
            {
                self.scroll_y = (self.scroll_y - y).max(0.0);
                cx.mark_dirty(DirtyFlags::TRANSFORM);
                cx.stop_propagation();
            }
        }
    }

    struct RowItem {
        paints: Rc<Cell<usize>>,
        overflow: EdgeInsets,
    }

    impl Widget for RowItem {
        fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            bc.constrain(Size::new(100.0, 30.0))
        }

        fn paint(&mut self, cx: &mut opale_core::widget::PaintCx<'_>) {
            self.paints.set(self.paints.get() + 1);
            let b = cx.bounds();
            cx.scene().fill_rect(b, Color::WHITE);
        }

        fn visual_overflow(&self) -> EdgeInsets {
            self.overflow
        }
    }

    let mut tree = UiTree::new(ScrollBox { scroll_y: 0.0 });
    let root = tree.root_id();
    let col = tree.add_child(root, Flex::column()).expect("root");
    let mut counts = Vec::new();
    for idx in 0..10 {
        let count = Rc::new(Cell::new(0));
        // 第 2 项 (y=60..90) 紧贴 60px 视口底部, 但有 10px 顶部外溢阴影, 必须保留不得误剔除.
        let overflow = if idx == 2 {
            EdgeInsets::ltrb(0.0, 10.0, 0.0, 0.0)
        } else {
            EdgeInsets::ZERO
        };
        tree.add_child(
            col,
            RowItem {
                paints: Rc::clone(&count),
                overflow,
            },
        )
        .expect("col");
        counts.push(count);
    }

    let vp = viewport(100, 60);
    tree.layout(vp);
    let mut scene = Scene::new();
    tree.paint(&mut scene);

    // 0, 1 在视口内, 2 靠顶部外溢阴影落入视口 -> 仅 0..=2 被绘制, 3..10 被剔除!
    assert_eq!(counts[0].get(), 1);
    assert_eq!(counts[1].get(), 1);
    assert_eq!(counts[2].get(), 1);
    for c in &counts[3..] {
        assert_eq!(c.get(), 0, "off-screen row should be culled");
    }

    // 向下滚动 30px (可见区变为 30..90): 项 1/2 复用完整缓存 (不重绘), 项 3 首次进入视口并绘制, 项 4..10 继续剔除.
    let mut commands = Vec::new();
    let scroll_ev = PlatformEvent::Scroll {
        window: win(),
        position: Point::new(10.0, 10.0),
        delta: ScrollDelta::Pixels { x: 0.0, y: -30.0 },
        modifiers: Modifiers::default(),
    };
    assert!(tree.dispatch_event(win(), vp, &scroll_ev, &mut commands));
    scene.clear();
    tree.paint(&mut scene);

    assert_eq!(counts[0].get(), 1);
    assert_eq!(counts[1].get(), 1, "still-visible row must reuse cache");
    assert_eq!(counts[2].get(), 1, "still-visible row must reuse cache");
    assert_eq!(
        counts[3].get(),
        0,
        "row 3 starts at y=90 outside 30..90 clip"
    );

    // 再滚 10px (可见区 40..100): 项 3 进入视口首次绘制.
    let scroll_more = PlatformEvent::Scroll {
        window: win(),
        position: Point::new(10.0, 10.0),
        delta: ScrollDelta::Pixels { x: 0.0, y: -10.0 },
        modifiers: Modifiers::default(),
    };
    assert!(tree.dispatch_event(win(), vp, &scroll_more, &mut commands));
    scene.clear();
    tree.paint(&mut scene);

    assert_eq!(counts[1].get(), 1);
    assert_eq!(counts[2].get(), 1);
    assert_eq!(counts[3].get(), 1, "newly visible row must paint once");
    for c in &counts[4..] {
        assert_eq!(c.get(), 0);
    }
}

#[test]
// 验证 UiTree::trim_idle 在大量节点卸载后回收尾部槽位容量且不影响树稳定性.
fn trim_idle_reclaims_node_capacity() {
    let mut tree = UiTree::new(Flex::column());
    let root = tree.root_id();
    let mut children = Vec::new();
    for _ in 0..300 {
        children.push(
            tree.add_child(root, SizedBox::exact(10.0, 10.0))
                .expect("root exists"),
        );
    }
    let peak_cap = tree.node_capacity();
    assert!(peak_cap >= 301);

    for id in children {
        assert!(tree.remove_subtree(id));
    }
    tree.trim_idle();

    assert_eq!(tree.len(), 1);
    assert!(tree.node_capacity() < peak_cap);

    // 收缩后继续新增节点与布局绘制应完全正常.
    let fresh = tree
        .add_child(root, Rectangle::new(Color::WHITE).size(20.0, 20.0))
        .expect("root exists");
    tree.layout(viewport(100, 100));
    assert_eq!(
        tree.rect(fresh),
        Some(kurbo::Rect::new(0.0, 0.0, 20.0, 20.0))
    );
}

#[test]
// 验证 Engine::prepare_frame_with_damage 精确追踪首帧全绘, 干净帧空脏区, 单点重绘, 移位与卸载脏矩形.
fn damage_tracks_paint_move_remove_and_clean() {
    use std::any::Any;

    use kurbo::Rect;
    use opale_core::{Engine, PatchQueue};

    struct MovableRow {
        shift_x: f64,
    }
    impl Widget for MovableRow {
        fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            if let Some(a) = cx.child_at(0) {
                cx.layout_child(a, bc.loosen());
                cx.place_child(a, Point::new(10.0, 10.0));
            }
            if let Some(b) = cx.child_at(1) {
                cx.layout_child(b, bc.loosen());
                cx.place_child(b, Point::new(self.shift_x, 10.0));
            }
            bc.max()
        }
        fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
            Some(self)
        }
    }

    let mut tree = UiTree::new(MovableRow { shift_x: 100.0 });
    let root = tree.root_id();
    let left = tree
        .add_child(root, Rectangle::new(Color::WHITE).size(20.0, 20.0))
        .expect("root exists");
    let right = tree
        .add_child(root, Rectangle::new(Color::BLACK).size(20.0, 20.0))
        .expect("root exists");

    let mut engine = Engine::new();
    engine.add_window(win(), tree, viewport(400, 200));

    // 1. 首帧必须强制全屏绘制 (damage = None).
    let f1 = engine.prepare_frame_with_damage(win()).expect("frame 1");
    assert!(f1.damage.is_none());

    // 2. 无改动干净帧返回空脏区切片 (Some(&[])).
    let f2 = engine.prepare_frame_with_damage(win()).expect("frame 2");
    assert_eq!(f2.damage, Some(&[][..]));

    // 3. 仅标左侧叶节点 PAINT: 脏区只覆盖 (10, 10, 30, 30).
    engine
        .tree_mut(win())
        .expect("tree")
        .mark_dirty(left, DirtyFlags::PAINT);
    let f3 = engine.prepare_frame_with_damage(win()).expect("frame 3");
    assert_eq!(f3.damage, Some(&[Rect::new(10.0, 10.0, 30.0, 30.0)][..]));

    // 4. 移动右侧子节点 (100 -> 200, 子片段复用): 脏区必须同时覆盖旧位置与新位置.
    let mut patches = PatchQueue::new();
    patches.update_widget(root, DirtyFlags::LAYOUT, |w| {
        if let Some(m) = w.as_any_mut().and_then(|a| a.downcast_mut::<MovableRow>()) {
            m.shift_x = 200.0;
        }
    });
    let mut cmds = Vec::new();
    engine.apply_patches(win(), &mut patches, &mut cmds);
    let f4 = engine.prepare_frame_with_damage(win()).expect("frame 4");
    let dmg4 = f4.damage.expect("move should stay partial");
    assert!(
        dmg4.iter().any(|r| r.contains(Point::new(110.0, 20.0))),
        "old position missing from damage: {dmg4:?}"
    );
    assert!(
        dmg4.iter().any(|r| r.contains(Point::new(210.0, 20.0))),
        "new position missing from damage: {dmg4:?}"
    );

    // 5. 移除右侧节点: 脏区覆盖其被移除前的旧位置 (200, 10, 220, 30).
    assert!(engine.tree_mut(win()).expect("tree").remove_subtree(right));
    let f5 = engine.prepare_frame_with_damage(win()).expect("frame 5");
    let dmg5 = f5.damage.expect("remove should stay partial");
    assert!(
        dmg5.iter().any(|r| r.contains(Point::new(210.0, 20.0))),
        "removed node rect missing from damage: {dmg5:?}"
    );
}
