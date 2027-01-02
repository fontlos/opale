use std::cell::RefCell;
use std::rc::Rc;

use kurbo::{Point, Size};
use opale_platform::command::CursorIcon;
use opale_platform::event::{
    ElementState, ImeEvent, KeyEvent, LogicalKey, Modifiers, NamedKey, PhysicalKey, PointerButton,
    PointerId, PointerType,
};
use opale_platform::window::PhysicalSize;
use opale_platform::{HostCommand, PlatformEvent, Viewport, WindowId};
use opale_scene::{Color, DrawOp, Scene};

use super::{DirtyFlags, UiTree};
use crate::event::{EventPhase, UiEvent};
use crate::layout::BoxConstraints;
use crate::widget::test_widgets::{TestRect as Rectangle, TestSizedBox as SizedBox};
use crate::widget::{Clip, EventCx, Flex, LayoutCx, Opacity, Padding, Stack, Visibility, Widget};

fn viewport(w: u32, h: u32) -> Viewport {
    Viewport::new(PhysicalSize::new(w, h), 1.0)
}

fn win() -> WindowId {
    WindowId::new(1)
}

struct Recorder {
    name: &'static str,
    size: Option<Size>,
    focusable: bool,
    cursor: Option<CursorIcon>,
    stop_on_bubble: bool,
    capture_on_down: bool,
    log: Rc<RefCell<Vec<String>>>,
}

impl Recorder {
    fn new(name: &'static str, log: Rc<RefCell<Vec<String>>>) -> Self {
        Self {
            name,
            size: None,
            focusable: false,
            cursor: None,
            stop_on_bubble: false,
            capture_on_down: false,
            log,
        }
    }

    fn with_size(mut self, w: f64, h: f64) -> Self {
        self.size = Some(Size::new(w, h));
        self
    }

    fn focusable(mut self) -> Self {
        self.focusable = true;
        self
    }

    fn with_cursor(mut self, cursor: CursorIcon) -> Self {
        self.cursor = Some(cursor);
        self
    }

    fn stop_on_bubble(mut self) -> Self {
        self.stop_on_bubble = true;
        self
    }

    fn capture_on_down(mut self) -> Self {
        self.capture_on_down = true;
        self
    }
}

impl Widget for Recorder {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = match self.size {
            Some(sz) => BoxConstraints::tight(bc.constrain(sz)),
            None => bc.loosen(),
        };
        let mut max_child = Size::ZERO;
        for child in cx.children() {
            let s = cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
            max_child.width = max_child.width.max(s.width);
            max_child.height = max_child.height.max(s.height);
        }
        match self.size {
            Some(sz) => bc.constrain(sz),
            None => bc.fill_or(max_child),
        }
    }

    fn focusable(&self) -> bool {
        self.focusable
    }

    fn cursor(&self) -> Option<CursorIcon> {
        self.cursor
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        let phase = match cx.phase() {
            EventPhase::Capture => "cap",
            EventPhase::Target => "tgt",
            EventPhase::Bubble => "bub",
        };
        match event {
            UiEvent::PointerDown { pointer, .. } => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:{phase}:down", self.name));
                if self.capture_on_down && cx.phase() == EventPhase::Target {
                    cx.capture_pointer(*pointer);
                    cx.set_cursor(CursorIcon::Grabbing);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                if self.stop_on_bubble && cx.phase() == EventPhase::Bubble {
                    cx.stop_propagation();
                }
            }
            UiEvent::PointerMove { position, .. } => {
                self.log.borrow_mut().push(format!(
                    "{}:{phase}:move({},{})",
                    self.name, position.x, position.y
                ));
            }
            UiEvent::PointerUp { .. } => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:{phase}:up", self.name));
            }
            UiEvent::PointerEnter { .. } => {
                self.log.borrow_mut().push(format!("{}:enter", self.name));
            }
            UiEvent::PointerLeave { .. } => {
                self.log.borrow_mut().push(format!("{}:leave", self.name));
            }
            UiEvent::FocusIn => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:focus_in", self.name));
            }
            UiEvent::FocusOut => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:focus_out", self.name));
            }
            UiEvent::Ime(ImeEvent::Commit(text)) if cx.phase() == EventPhase::Target => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:ime:{text}", self.name));
                cx.mark_handled();
            }
            UiEvent::WindowFocused(false) if cx.phase() == EventPhase::Target => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:win_blur", self.name));
            }
            UiEvent::Scroll { .. } => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:{phase}:scroll", self.name));
            }
            UiEvent::PinchZoom { .. } => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:{phase}:pinch", self.name));
            }
            _ => {}
        }
    }
}

#[test]
fn hit_test_respects_z_order_clip_and_transparent_layout_containers() {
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
fn three_phase_capture_target_bubble_and_stop_propagation() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Recorder::new("root", Rc::clone(&log)));
    let mid = tree
        .add_child(
            tree.root_id(),
            Recorder::new("mid", Rc::clone(&log)).stop_on_bubble(),
        )
        .expect("root exists");
    let _leaf = tree
        .add_child(
            mid,
            Recorder::new("leaf", Rc::clone(&log)).with_size(50.0, 50.0),
        )
        .expect("mid exists");

    let vp = viewport(100, 100);
    tree.layout(vp);

    let mut commands = Vec::new();
    let down = PlatformEvent::PointerDown {
        window: win(),
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(10.0, 10.0),
        modifiers: Modifiers::default(),
    };
    let handled = tree.dispatch_event(win(), vp, &down, &mut commands);

    assert!(handled);
    // root:bub:down 因 mid 在冒泡期 stop_propagation 被阻断.
    assert_eq!(
        *log.borrow(),
        vec![
            "root:cap:down",
            "mid:cap:down",
            "leaf:tgt:down",
            "mid:bub:down"
        ]
    );
}

#[test]
fn hover_synthesis_and_pointer_capture_work_end_to_end() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let left = tree
        .add_child(
            tree.root_id(),
            Recorder::new("left", Rc::clone(&log))
                .with_size(40.0, 40.0)
                .capture_on_down(),
        )
        .expect("root exists");
    let _right = tree
        .add_child(
            tree.root_id(),
            Recorder::new("right", Rc::clone(&log)).with_size(40.0, 40.0),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    // 移入 left -> 合成 left:enter.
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
    assert!(log.borrow().contains(&"left:enter".to_owned()));

    // 按下 left 并捕获指针 -> 产生 SetCursor 与 RequestRedraw 命令.
    log.borrow_mut().clear();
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
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), Some(left));
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Grabbing,
    }));
    assert!(commands.contains(&HostCommand::RequestRedraw(win())));

    // 拖拽到窗口远端 (90, 90) 仍路由到被捕获的 left.
    log.borrow_mut().clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(90.0, 90.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(*log.borrow(), vec!["left:tgt:move(90,90)"]);

    // 抬起指针后自动释放捕获.
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerUp {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(90.0, 90.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), None);
}

#[test]
fn tab_focus_traversal_and_ime_delivery_to_focused_node() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let first = tree
        .add_child(
            tree.root_id(),
            Recorder::new("first", Rc::clone(&log))
                .with_size(40.0, 20.0)
                .focusable(),
        )
        .expect("root exists");
    let second = tree
        .add_child(
            tree.root_id(),
            Recorder::new("second", Rc::clone(&log))
                .with_size(40.0, 20.0)
                .focusable(),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    let tab_press = PlatformEvent::KeyInput {
        window: win(),
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Tab),
            physical_key: PhysicalKey::Tab,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            text: None,
        },
    };

    assert!(tree.dispatch_event(win(), vp, &tab_press, &mut commands));
    assert_eq!(tree.focused(), Some(first));

    assert!(tree.dispatch_event(win(), vp, &tab_press, &mut commands));
    assert_eq!(tree.focused(), Some(second));

    // IME 提交定向送到当前焦点 second.
    let ime = PlatformEvent::Ime {
        window: win(),
        event: ImeEvent::Commit("测试".to_owned()),
    };
    assert!(tree.dispatch_event(win(), vp, &ime, &mut commands));

    assert_eq!(
        *log.borrow(),
        vec![
            "first:focus_in",
            "first:focus_out",
            "second:focus_in",
            "second:ime:测试",
        ]
    );
}

#[test]
fn pointer_down_outside_focused_node_clears_focus() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let input = tree
        .add_child(
            tree.root_id(),
            Recorder::new("input", Rc::clone(&log))
                .with_size(40.0, 20.0)
                .focusable(),
        )
        .expect("root exists");
    let _other = tree
        .add_child(
            tree.root_id(),
            Recorder::new("other", Rc::clone(&log)).with_size(40.0, 20.0),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    tree.set_focus(win(), &vp, Some(input), &mut commands);
    assert_eq!(tree.focused(), Some(input));

    // 点击焦点节点自身保持焦点不变.
    let down_inside = PlatformEvent::PointerDown {
        window: win(),
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(10.0, 10.0),
        modifiers: Modifiers::default(),
    };
    tree.dispatch_event(win(), vp, &down_inside, &mut commands);
    assert_eq!(tree.focused(), Some(input));

    // 点击非可聚焦兄弟节点 -> 自动触发 FocusOut 并清空焦点.
    let down_outside = PlatformEvent::PointerDown {
        window: win(),
        pointer: PointerId::PRIMARY,
        pointer_type: PointerType::Mouse,
        button: PointerButton::Left,
        position: Point::new(60.0, 10.0),
        modifiers: Modifiers::default(),
    };
    tree.dispatch_event(win(), vp, &down_outside, &mut commands);
    assert_eq!(tree.focused(), None);
    assert!(log.borrow().contains(&"input:focus_out".to_owned()));
}

#[test]
fn visibility_preserves_layout_while_skipping_paint_hit_test_and_focus() {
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
fn opacity_wraps_child_fragment_in_layer_and_skips_zero() {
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
fn hiding_focused_node_clears_focus_emits_focus_out_and_blocks_key_and_ime() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Stack::new());
    let vis = tree
        .add_child(tree.root_id(), Visibility::new(true))
        .expect("root exists");
    let input = tree
        .add_child(
            vis,
            Recorder::new("input", Rc::clone(&log))
                .with_size(80.0, 30.0)
                .focusable(),
        )
        .expect("vis exists");

    let vp = viewport(100, 100);
    tree.layout(vp);

    let mut commands = Vec::new();
    tree.set_focus(win(), &vp, Some(input), &mut commands);
    assert_eq!(tree.focused(), Some(input));

    // 通过 Patch 隐藏祖先 Visibility -> focused() 立刻返回 None.
    let mut queue = crate::PatchQueue::new();
    queue.update_widget(vis, DirtyFlags::PAINT, |w| {
        if let Some(v) = w.as_any_mut().and_then(|a| a.downcast_mut::<Visibility>()) {
            v.set_visible(false);
        }
    });
    tree.apply_patches(&mut queue);
    assert_eq!(tree.focused(), None);

    // 紧接着到达的 IME 事件应先向隐藏节点合成 FocusOut, 且不再向其投递 IME.
    log.borrow_mut().clear();
    let ime = PlatformEvent::Ime {
        window: win(),
        event: ImeEvent::Commit("secret".to_owned()),
    };
    let handled = tree.dispatch_event(win(), vp, &ime, &mut commands);
    assert!(!handled);
    assert_eq!(*log.borrow(), vec!["input:focus_out"]);

    // 尝试对隐藏节点 set_focus 应被拒绝.
    tree.set_focus(win(), &vp, Some(input), &mut commands);
    assert_eq!(tree.focused(), None);
}

#[test]
fn transform_dirty_flag_invalidates_cached_fragment_and_clears_after_paint() {
    let paint_count = Rc::new(RefCell::new(0_usize));

    struct CountingPaint(Rc<RefCell<usize>>);
    impl Widget for CountingPaint {
        fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
            bc.constrain(Size::new(20.0, 20.0))
        }
        fn paint(&mut self, _cx: &mut crate::widget::PaintCx<'_>) {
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
fn opacity_visibility_and_clip_wrappers_forward_expanded_flex_factor() {
    use crate::widget::Expanded;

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
fn disabled_wrapper_blocks_hit_focus_ime_merges_semantics_keeps_paint_and_forwards_flex() {
    use crate::a11y::{Role, Semantics};
    use crate::widget::{Disabled, Expanded};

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
    let mut queue = crate::PatchQueue::new();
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
fn clip_rounded_emits_rounded_rect_clip_and_rejects_outer_corner_hits() {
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

    // 验证 SceneFragment 录制了 ClipShape::RoundedRect.
    let mut scene = Scene::new();
    tree.paint(&mut scene);
    let DrawOp::IncludeFragment {
        fragment: root_frag,
        ..
    } = &scene.ops()[0]
    else {
        panic!("expected root fragment");
    };
    let DrawOp::IncludeFragment {
        fragment: clip_frag,
        ..
    } = &root_frag.ops()[0]
    else {
        panic!("expected clip fragment");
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
fn nested_widget_cursor_resolves_bottom_up_along_hovered_path() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree =
        UiTree::new(Recorder::new("outer", Rc::clone(&log)).with_cursor(CursorIcon::Pointer));
    let _inner = tree
        .add_child(
            tree.root_id(),
            Recorder::new("inner", Rc::clone(&log))
                .with_size(40.0, 40.0)
                .with_cursor(CursorIcon::Text),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    // 移入嵌套子元素 -> 应解析为最内层 Text 光标.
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
    assert_eq!(tree.active_cursor(), CursorIcon::Text);
    assert_eq!(
        commands,
        vec![HostCommand::SetCursor {
            window: win(),
            cursor: CursorIcon::Text,
        }]
    );

    // 移出子元素但仍停留在父元素上 -> 恢复父元素 Pointer 光标, 不回退到 Default.
    commands.clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(60.0, 60.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.active_cursor(), CursorIcon::Pointer);
    assert_eq!(
        commands,
        vec![HostCommand::SetCursor {
            window: win(),
            cursor: CursorIcon::Pointer,
        }]
    );

    // 在父元素内部继续移动不重复发送 SetCursor.
    commands.clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(70.0, 70.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert!(commands.is_empty());

    // 指针离开窗口 -> 恢复 Default 光标.
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerLeave {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
        },
        &mut commands,
    );
    assert_eq!(tree.active_cursor(), CursorIcon::Default);
    assert_eq!(
        commands,
        vec![HostCommand::SetCursor {
            window: win(),
            cursor: CursorIcon::Default,
        }]
    );
}

#[test]
fn pointer_up_after_drag_outside_refreshes_hover_and_resets_cursor() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Stack::new());
    let btn = tree
        .add_child(
            tree.root_id(),
            Recorder::new("btn", Rc::clone(&log))
                .with_size(40.0, 40.0)
                .with_cursor(CursorIcon::Pointer)
                .capture_on_down(),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    // 悬停并按下捕获.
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
    assert_eq!(tree.active_cursor(), CursorIcon::Pointer);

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
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), Some(btn));
    assert_eq!(tree.active_cursor(), CursorIcon::Grabbing);

    // 拖到按钮区域外并松开 -> 释放捕获, 合成 PointerLeave 并恢复 Default 光标.
    log.borrow_mut().clear();
    commands.clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PointerUp {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(80.0, 80.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), None);
    assert!(tree.hovered_path().is_empty());
    assert!(log.borrow().contains(&"btn:leave".to_owned()));
    assert_eq!(tree.active_cursor(), CursorIcon::Default);
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Default,
    }));
}

#[test]
fn engine_apply_patches_reconciles_disabled_and_removed_interaction_immediately() {
    use crate::Engine;
    use crate::widget::Disabled;

    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Stack::new());
    let dis = tree
        .add_child(tree.root_id(), Disabled::new(false))
        .expect("root exists");
    let btn = tree
        .add_child(
            dis,
            Recorder::new("btn", Rc::clone(&log))
                .with_size(60.0, 40.0)
                .focusable()
                .with_cursor(CursorIcon::Pointer),
        )
        .expect("dis exists");

    let vp = viewport(100, 100);
    let mut engine = Engine::new();
    engine.add_window(win(), tree, vp);
    let _ = engine.prepare_frame(win());

    let mut commands = Vec::new();
    engine.handle_event(
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(20.0, 20.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    engine
        .tree_mut(win())
        .expect("window exists")
        .set_focus(win(), &vp, Some(btn), &mut commands);
    assert_eq!(
        engine.tree(win()).expect("window exists").active_cursor(),
        CursorIcon::Pointer
    );

    // 仅通过 Patch 禁用祖先 Disabled: 无需等待下一次输入事件即刻发出 FocusOut/PointerLeave/SetCursor(Default).
    log.borrow_mut().clear();
    commands.clear();
    let mut queue = crate::PatchQueue::new();
    queue.update_widget(dis, DirtyFlags::PAINT | DirtyFlags::A11Y, |w| {
        if let Some(d) = w.as_any_mut().and_then(|a| a.downcast_mut::<Disabled>()) {
            d.set_disabled(true);
        }
    });
    engine.apply_patches(win(), &mut queue, &mut commands);

    let t = engine.tree(win()).expect("window exists");
    assert_eq!(t.focused(), None);
    assert!(!t.hovered_path().contains(&btn));
    assert_eq!(t.active_cursor(), CursorIcon::Default);
    assert!(log.borrow().contains(&"btn:focus_out".to_owned()));
    assert!(log.borrow().contains(&"btn:leave".to_owned()));
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Default,
    }));

    // 再次启用并悬停后直接移除子树 -> 光标立即恢复 Default.
    queue.update_widget(dis, DirtyFlags::PAINT | DirtyFlags::A11Y, |w| {
        if let Some(d) = w.as_any_mut().and_then(|a| a.downcast_mut::<Disabled>()) {
            d.set_disabled(false);
        }
    });
    engine.apply_patches(win(), &mut queue, &mut commands);
    commands.clear();
    engine.handle_event(
        &PlatformEvent::PointerMove {
            window: win(),
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            position: Point::new(20.0, 20.0),
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    assert_eq!(
        engine.tree(win()).expect("window exists").active_cursor(),
        CursorIcon::Pointer
    );

    commands.clear();
    queue.mutate_tree(move |t| {
        t.remove_subtree(dis);
    });
    engine.apply_patches(win(), &mut queue, &mut commands);
    assert_eq!(
        engine.tree(win()).expect("window exists").active_cursor(),
        CursorIcon::Default
    );
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Default,
    }));
}

#[test]
fn window_blur_clears_pointer_captures_and_notifies_captured_node() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Stack::new());
    let btn = tree
        .add_child(
            tree.root_id(),
            Recorder::new("btn", Rc::clone(&log))
                .with_size(40.0, 40.0)
                .capture_on_down(),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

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
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), Some(btn));
    assert_eq!(tree.active_cursor(), CursorIcon::Grabbing);

    // 窗口失焦时即使按钮不可聚焦, 也应释放捕获, 通知失焦并恢复默认光标.
    log.borrow_mut().clear();
    commands.clear();
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::WindowFocused {
            window: win(),
            focused: false,
        },
        &mut commands,
    );
    assert_eq!(tree.pointer_capture(PointerId::PRIMARY), None);
    assert!(log.borrow().contains(&"btn:win_blur".to_owned()));
    assert_eq!(tree.active_cursor(), CursorIcon::Default);
    assert!(commands.contains(&HostCommand::SetCursor {
        window: win(),
        cursor: CursorIcon::Default,
    }));
}

#[test]
fn cached_layout_hit_preserves_world_origins_without_relayout() {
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
fn shift_tab_traverses_focus_in_reverse_order() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Flex::row());
    let first = tree
        .add_child(
            tree.root_id(),
            Recorder::new("first", Rc::clone(&log))
                .with_size(30.0, 20.0)
                .focusable(),
        )
        .expect("root exists");
    let second = tree
        .add_child(
            tree.root_id(),
            Recorder::new("second", Rc::clone(&log))
                .with_size(30.0, 20.0)
                .focusable(),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();
    let shift_tab = PlatformEvent::KeyInput {
        window: win(),
        event: KeyEvent {
            logical_key: LogicalKey::Named(NamedKey::Tab),
            physical_key: PhysicalKey::Tab,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
            text: None,
        },
    };

    // 无焦点时按 Shift+Tab 应回绕聚焦最后一个可聚焦节点, 再按一次回到第一个.
    assert!(tree.dispatch_event(win(), vp, &shift_tab, &mut commands));
    assert_eq!(tree.focused(), Some(second));
    assert!(tree.dispatch_event(win(), vp, &shift_tab, &mut commands));
    assert_eq!(tree.focused(), Some(first));
    assert!(tree.dispatch_event(win(), vp, &shift_tab, &mut commands));
    assert_eq!(tree.focused(), Some(second));
}

#[test]
fn remove_subtree_clears_focus_capture_and_hover_references() {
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
fn scroll_and_pinch_zoom_route_to_hit_target_and_bubble() {
    use opale_platform::event::ScrollDelta;

    let log = Rc::new(RefCell::new(Vec::new()));
    let mut tree = UiTree::new(Recorder::new("root", Rc::clone(&log)));
    let _leaf = tree
        .add_child(
            tree.root_id(),
            Recorder::new("leaf", Rc::clone(&log)).with_size(40.0, 40.0),
        )
        .expect("root exists");

    let vp = viewport(100, 100);
    tree.layout(vp);
    let mut commands = Vec::new();

    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::Scroll {
            window: win(),
            position: Point::new(10.0, 10.0),
            delta: ScrollDelta::Pixels { x: 0.0, y: -16.0 },
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    tree.dispatch_event(
        win(),
        vp,
        &PlatformEvent::PinchZoom {
            window: win(),
            position: Point::new(10.0, 10.0),
            delta: 0.25,
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );

    assert_eq!(
        *log.borrow(),
        vec![
            "root:cap:scroll",
            "leaf:tgt:scroll",
            "root:bub:scroll",
            "root:cap:pinch",
            "leaf:tgt:pinch",
            "root:bub:pinch",
        ]
    );
}

#[test]
fn child_move_without_resize_invalidates_parent_fragment_and_reuses_child() {
    use std::any::Any;
    use std::cell::Cell;

    use kurbo::Rect;

    use crate::PatchQueue;
    use crate::widget::PaintCx;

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
fn set_children_deduplicates_rejects_cycles_and_dirties_previous_parent() {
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
fn invalidate_subtree_and_paint_cx_disabled_propagate_top_down() {
    use std::cell::Cell;

    use crate::PatchQueue;
    use crate::widget::{Disabled, PaintCx};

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
fn child_offset_transform_reuses_child_fragment_updates_hit_test_and_paints_overlay_last() {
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

        fn paint_overlay(&mut self, cx: &mut crate::widget::PaintCx<'_>) {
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

        fn paint(&mut self, cx: &mut crate::widget::PaintCx<'_>) {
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

    // 验证覆盖层绘制发生在子片段录制之后 (位于外层片段末尾).
    let root_frag = match scene.ops().first() {
        Some(DrawOp::IncludeFragment { fragment, .. }) => fragment,
        other => panic!("expected root fragment, got {other:?}"),
    };
    let scroll_frag = match root_frag.ops().first() {
        Some(DrawOp::IncludeFragment { fragment, .. }) => fragment,
        other => panic!("expected scroll fragment, got {other:?}"),
    };
    assert!(
        matches!(scroll_frag.ops().last(), Some(DrawOp::FillRect { .. })),
        "overlay should be recorded after children and clip pop: {:?}",
        scroll_frag.ops()
    );
}
