use std::cell::Cell;
use std::rc::Rc;

use kurbo::{Rect, Size};
use opale_platform::Viewport;
use opale_platform::window::PhysicalSize;
use opale_scene::{Color, DrawOp, Scene};

use super::*;
use crate::layout::{AlignItems, Alignment, BoxConstraints, Justify};
use crate::tree::{DirtyFlags, UiTree};
use test_widgets::{TestRect as Rectangle, TestSizedBox as SizedBox};

pub(crate) mod test_widgets {
    use kurbo::{Point, Rect, RoundedRect, Size};
    use opale_scene::Color;

    use crate::layout::BoxConstraints;
    use crate::widget::{LayoutCx, PaintCx, Widget};

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct TestRect {
        color: Color,
        corner_radius: f64,
        preferred_size: Option<Size>,
    }

    impl TestRect {
        pub(crate) const fn new(color: Color) -> Self {
            Self {
                color,
                corner_radius: 0.0,
                preferred_size: None,
            }
        }

        pub(crate) fn rounded(mut self, radius: f64) -> Self {
            self.corner_radius = radius.max(0.0);
            self
        }

        pub(crate) fn size(mut self, width: f64, height: f64) -> Self {
            self.preferred_size = Some(Size::new(width.max(0.0), height.max(0.0)));
            self
        }
    }

    impl Widget for TestRect {
        fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            let size = match self.preferred_size {
                Some(preferred) => bc.constrain(preferred),
                None => bc.fill_or(Size::ZERO),
            };
            let child_bc = BoxConstraints::loose(size);
            for idx in 0..cx.child_count() {
                if let Some(child) = cx.child_at(idx) {
                    cx.layout_child(child, child_bc);
                    cx.place_child(child, Point::ZERO);
                }
            }
            size
        }

        fn paint(&mut self, cx: &mut PaintCx<'_>) {
            let bounds = cx.bounds();
            if self.corner_radius > 0.0 {
                cx.scene().fill_rounded_rect(
                    RoundedRect::from_rect(bounds, self.corner_radius),
                    self.color,
                );
            } else {
                cx.scene().fill_rect(bounds, self.color);
            }
        }
    }

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct TestSizedBox {
        width: f64,
        height: f64,
    }

    impl TestSizedBox {
        pub(crate) fn exact(width: f64, height: f64) -> Self {
            Self {
                width: width.max(0.0),
                height: height.max(0.0),
            }
        }
    }

    impl Widget for TestSizedBox {
        fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            let w = self.width.clamp(bc.min().width, bc.max().width);
            let h = self.height.clamp(bc.min().height, bc.max().height);
            let child_bc = BoxConstraints::tight(Size::new(w, h));
            for idx in 0..cx.child_count() {
                if let Some(child) = cx.child_at(idx) {
                    cx.layout_child(child, child_bc);
                    cx.place_child(child, Point::ZERO);
                }
            }
            bc.constrain(Size::new(w, h))
        }

        fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
            false
        }
    }
}

fn viewport(w: u32, h: u32) -> Viewport {
    Viewport::new(PhysicalSize::new(w, h), 1.0)
}

#[test]
fn padding_and_rounded_rectangle_layout_and_paint() {
    let mut tree = UiTree::new(Rectangle::new(Color::from_rgb8(30, 30, 46)));
    let padded = tree
        .add_child(tree.root_id(), Padding::all(32.0))
        .expect("root exists");
    let rect = tree
        .add_child(
            padded,
            Rectangle::new(Color::from_rgb8(137, 180, 250)).rounded(16.0),
        )
        .expect("padded exists");

    tree.layout(viewport(200, 100));

    assert_eq!(tree.root_rect(), Rect::new(0.0, 0.0, 200.0, 100.0));
    assert_eq!(tree.rect(rect), Some(Rect::new(32.0, 32.0, 168.0, 68.0)));

    let mut scene = Scene::new();
    tree.paint(&mut scene);
    // 根节点以 SceneFragment 形式录制: 递归扁平检查包含 FillRect 与 FillRoundedRect.
    fn collect_ops<'a>(ops: &'a [DrawOp], out: &mut Vec<&'a DrawOp>) {
        for op in ops {
            match op {
                DrawOp::IncludeFragment { fragment, .. } => collect_ops(fragment.ops(), out),
                other => out.push(other),
            }
        }
    }
    let mut flat = Vec::new();
    collect_ops(scene.ops(), &mut flat);
    assert!(matches!(
        flat.as_slice(),
        [DrawOp::FillRect { .. }, DrawOp::FillRoundedRect { .. }]
    ));
}

#[test]
fn flex_row_distributes_fixed_gap_and_expanded_children() {
    let mut tree = UiTree::new(Flex::row().gap(10.0).align(AlignItems::Stretch));
    let root = tree.root_id();

    let left = tree
        .add_child(root, SizedBox::exact(40.0, 20.0))
        .expect("root exists");
    let mid_exp = tree
        .add_child(root, Expanded::new(1.0))
        .expect("root exists");
    let mid = tree
        .add_child(mid_exp, Rectangle::new(Color::WHITE))
        .expect("expanded exists");
    let right_exp = tree
        .add_child(root, Expanded::new(2.0))
        .expect("root exists");
    let right = tree
        .add_child(right_exp, Rectangle::new(Color::BLACK))
        .expect("expanded exists");

    // 总宽 300: 固定 40 + 2 个 gap(20) = 60, 剩余 240 按 1:2 分为 80 和 160.
    tree.layout(viewport(300, 100));

    assert_eq!(
        tree.rect(left),
        Some(Rect::from_origin_size((0.0, 0.0), (40.0, 100.0)))
    );
    assert_eq!(
        tree.rect(mid),
        Some(Rect::from_origin_size((50.0, 0.0), (80.0, 100.0)))
    );
    assert_eq!(
        tree.rect(right),
        Some(Rect::from_origin_size((140.0, 0.0), (160.0, 100.0)))
    );
}

#[test]
fn expanded_preserves_child_cross_axis_size_when_cross_is_unbounded() {
    // Column -> Row -> [Expanded(Rectangle 20x42), Fixed 80x42]:
    // Row 交叉轴 (高度) 无界, Expanded 应透传交叉轴约束保留子控件自然高度 42.
    let mut tree = UiTree::new(Flex::column().align(AlignItems::Stretch));
    let row = tree
        .add_child(tree.root_id(), Flex::row().gap(10.0))
        .expect("root exists");
    let exp = tree.add_child(row, Expanded::new(1.0)).expect("row exists");
    let input_box = tree
        .add_child(exp, Rectangle::new(Color::WHITE).size(20.0, 42.0))
        .expect("exp exists");
    let btn = tree
        .add_child(row, Rectangle::new(Color::BLACK).size(80.0, 42.0))
        .expect("row exists");

    tree.layout(viewport(300, 200));

    assert_eq!(
        tree.rect(input_box),
        Some(Rect::from_origin_size((0.0, 0.0), (210.0, 42.0)))
    );
    assert_eq!(
        tree.rect(btn),
        Some(Rect::from_origin_size((220.0, 0.0), (80.0, 42.0)))
    );
}

#[test]
fn flex_column_respects_main_and_cross_alignment() {
    let mut tree = UiTree::new(
        Flex::column()
            .justify(Justify::SpaceBetween)
            .align(AlignItems::Center),
    );
    let root = tree.root_id();
    let top = tree
        .add_child(root, Rectangle::new(Color::WHITE).size(60.0, 20.0))
        .expect("root exists");
    let bottom = tree
        .add_child(root, Rectangle::new(Color::BLACK).size(100.0, 30.0))
        .expect("root exists");

    tree.layout(viewport(200, 100));

    assert_eq!(
        tree.rect(top),
        Some(Rect::from_origin_size((70.0, 0.0), (60.0, 20.0)))
    );
    assert_eq!(
        tree.rect(bottom),
        Some(Rect::from_origin_size((50.0, 70.0), (100.0, 30.0)))
    );
}

#[test]
fn align_and_stack_position_children_in_container_bounds() {
    let mut tree = UiTree::new(Stack::new().align(Alignment::CENTER));
    let root = tree.root_id();
    let bg = tree
        .add_child(root, Rectangle::new(Color::BLACK).size(200.0, 100.0))
        .expect("root exists");
    let badge = tree
        .add_child(root, Rectangle::new(Color::WHITE).size(40.0, 20.0))
        .expect("root exists");

    tree.layout(viewport(200, 100));

    assert_eq!(tree.rect(bg), Some(Rect::new(0.0, 0.0, 200.0, 100.0)));
    assert_eq!(tree.rect(badge), Some(Rect::new(80.0, 40.0, 120.0, 60.0)));

    let mut align_tree = UiTree::new(Align::new(Alignment::BOTTOM_RIGHT));
    let leaf = align_tree
        .add_child(
            align_tree.root_id(),
            Rectangle::new(Color::WHITE).size(30.0, 10.0),
        )
        .expect("root exists");
    align_tree.layout(viewport(100, 50));
    assert_eq!(
        align_tree.rect(leaf),
        Some(Rect::new(70.0, 40.0, 100.0, 50.0))
    );
}

#[test]
fn incremental_layout_cache_skips_clean_subtrees() {
    struct CountingLeaf {
        size: Size,
        calls: Rc<Cell<usize>>,
    }

    impl Widget for CountingLeaf {
        fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            self.calls.set(self.calls.get() + 1);
            bc.constrain(self.size)
        }
    }

    let left_calls = Rc::new(Cell::new(0));
    let right_calls = Rc::new(Cell::new(0));

    let mut tree = UiTree::new(Flex::row());
    let left = tree
        .add_child(
            tree.root_id(),
            CountingLeaf {
                size: Size::new(50.0, 20.0),
                calls: Rc::clone(&left_calls),
            },
        )
        .expect("root exists");
    let _right = tree
        .add_child(
            tree.root_id(),
            CountingLeaf {
                size: Size::new(60.0, 20.0),
                calls: Rc::clone(&right_calls),
            },
        )
        .expect("root exists");

    // 首次布局两侧各计算一次.
    tree.layout(viewport(200, 100));
    assert_eq!(left_calls.get(), 1);
    assert_eq!(right_calls.get(), 1);

    // 视口不变且无脏位, 整棵树缓存命中.
    tree.layout(viewport(200, 100));
    assert_eq!(left_calls.get(), 1);
    assert_eq!(right_calls.get(), 1);

    // 仅标记左侧脏: 左侧重算, 右侧仍命中缓存跳过.
    tree.mark_dirty(left, DirtyFlags::LAYOUT);
    tree.layout(viewport(200, 100));
    assert_eq!(left_calls.get(), 2);
    assert_eq!(right_calls.get(), 1);

    // 仅标记左侧 PAINT 脏: 不触发任何布局重算.
    tree.mark_dirty(left, DirtyFlags::PAINT);
    tree.layout(viewport(200, 100));
    assert_eq!(left_calls.get(), 2);
    assert_eq!(right_calls.get(), 1);
}

#[test]
fn remove_subtree_frees_descendants_and_dirties_parent() {
    let mut tree = UiTree::new(Stack::new());
    let root = tree.root_id();
    let branch = tree
        .add_child(root, Padding::all(8.0))
        .expect("root exists");
    let leaf = tree
        .add_child(branch, Rectangle::new(Color::WHITE))
        .expect("branch exists");

    assert_eq!(tree.len(), 3);
    tree.layout(viewport(100, 100));
    assert!(
        !tree
            .dirty_flags(root)
            .expect("root alive")
            .intersects(DirtyFlags::LAYOUT)
    );

    assert!(!tree.remove_subtree(root));
    assert!(tree.remove_subtree(branch));
    assert_eq!(tree.len(), 1);
    assert!(!tree.contains(branch));
    assert!(!tree.contains(leaf));
    assert!(
        tree.dirty_flags(root)
            .expect("root alive")
            .contains(DirtyFlags::LAYOUT | DirtyFlags::PAINT)
    );
}

#[test]
fn wrap_flows_items_across_runs_with_gaps_and_cross_alignment() {
    let mut tree = UiTree::new(Wrap::new().gap(10.0).run_gap(8.0).align(AlignItems::Center));
    let root = tree.root_id();
    // 容器宽 100px: [40x20, 40x30] -> 总宽 90px (第一行高 30px), [50x16] 换行到 y=38.
    let a = tree
        .add_child(root, Rectangle::new(Color::WHITE).size(40.0, 20.0))
        .expect("root exists");
    let b = tree
        .add_child(root, Rectangle::new(Color::WHITE).size(40.0, 30.0))
        .expect("root exists");
    let c = tree
        .add_child(root, Rectangle::new(Color::WHITE).size(50.0, 16.0))
        .expect("root exists");

    tree.layout(viewport(100, 100));

    // AlignItems::Center 使 a 在 30px 行高内垂直居中 (y = 5.0).
    assert_eq!(tree.rect(a), Some(Rect::new(0.0, 5.0, 40.0, 25.0)));
    assert_eq!(tree.rect(b), Some(Rect::new(50.0, 0.0, 90.0, 30.0)));
    assert_eq!(tree.rect(c), Some(Rect::new(0.0, 38.0, 50.0, 54.0)));
}
