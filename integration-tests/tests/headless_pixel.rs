//! End-to-end headless offscreen pixel regression tests exercising the public `opale` API.

#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::rc::Rc;

use integration_tests::{build_deterministic_text_system, pointer_click, render_frame};
use opale::engine::tree::DirtyFlags;
use opale::engine::{
    Engine, PatchQueue, PlatformEvent, drain_patches_until_quiescent, mount_root_view,
    mount_root_view_with_text,
};
use opale::event::{ElementState, KeyEvent, LogicalKey, Modifiers, PhysicalKey, ScrollDelta};
use opale::geometry::Point;
use opale::layout::Alignment;
use opale::prelude::*;
use opale::reactive::ReactiveRuntime;
use opale::style::{Theme, theme_provider};
use opale::text::FontFamily;
use opale::window::{PhysicalSize, Viewport, WindowId};
use opale_render::Renderer;
use opale_render_vello_cpu::CpuRenderer;

#[test]
// 验证点击触发信号更新, 补丁落盘并驱动离屏渲染像素变化.
fn pixel_click_updates_box() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut active = rt.enter(|| rt.root_scope().create_signal(false));

    let blue = Color::from_rgb8(40, 120, 240);
    let green = Color::from_rgb8(40, 210, 120);

    let tree = mount_root_view(&rt, &patches, || {
        container()
            .background(Color::from_rgb8(20, 20, 30))
            .align(Alignment::CENTER)
            .child(
                column()
                    .gap(10.0)
                    .child(
                        container()
                            .size(80.0, 40.0)
                            .background(move || if active.get() { green } else { blue }),
                    )
                    .child(
                        button(container().size(20.0, 20.0))
                            .size(80.0, 40.0)
                            .on_click(move || active.update(|v| *v = !*v)),
                    ),
            )
    });

    let win = WindowId::new(1);
    let mut engine = Engine::new();
    engine.add_window(win, tree, Viewport::new(PhysicalSize::new(100, 100), 1.0));

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(PhysicalSize::new(100, 100))
        .unwrap();

    let before = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);
    assert_eq!(before.pixel(50, 25), Some([40, 120, 240, 255]));

    let mut commands = Vec::new();
    rt.batch(|| {
        for ev in pointer_click(win, 50.0, 75.0) {
            engine.handle_event(&ev, &mut commands);
        }
    });
    let touched = drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

    let after = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);
    assert_eq!(after.pixel(50, 25), Some([40, 210, 120, 255]));
}

#[test]
// 验证点击更新 Label 文本, 按需同步字体并改变离屏字形像素.
fn pixel_label_text_and_fonts() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text = build_deterministic_text_system();
    let mut expanded = rt.enter(|| rt.root_scope().create_signal(false));

    let fg = Color::from_rgb8(240, 240, 255);
    let bg = Color::from_rgb8(16, 16, 24);

    let tree = mount_root_view_with_text(&rt, &patches, &text, || {
        container().background(bg).padding(10.0).child(
            column()
                .gap(16.0)
                .child(
                    label(move || {
                        if expanded.get() {
                            "AAAA".to_owned()
                        } else {
                            "A".to_owned()
                        }
                    })
                    .family(FontFamily::named("OpaleTest"))
                    .font_size(20.0)
                    .color(fg),
                )
                .child(
                    button(
                        label("GO")
                            .family(FontFamily::named("OpaleTest"))
                            .font_size(16.0)
                            .color(fg),
                    )
                    .size(100.0, 40.0)
                    .on_click(move || expanded.set(true)),
                ),
        )
    });

    let win = WindowId::new(1);
    let mut engine = Engine::new();
    engine.add_window(win, tree, Viewport::new(PhysicalSize::new(140, 120), 1.0));

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(PhysicalSize::new(140, 120))
        .unwrap();

    let before = render_frame(&mut engine, win, &mut renderer, target, bg, Some(&text));
    assert!(
        (10..24).any(|x| (12..32).any(|y| before.pixel(x, y) == Some([240, 240, 255, 255]))),
        "expected first glyph pixels for 'A'"
    );
    assert!(
        !(46..60).any(|x| (12..32).any(|y| before.pixel(x, y) == Some([240, 240, 255, 255]))),
        "fourth glyph slot should be empty before click"
    );

    let mut commands = Vec::new();
    for ev in pointer_click(win, 60.0, 70.0) {
        rt.batch(|| {
            engine.handle_event(&ev, &mut commands);
        });
    }
    let touched = drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
    assert!(touched.contains(DirtyFlags::LAYOUT | DirtyFlags::PAINT));

    let after = render_frame(&mut engine, win, &mut renderer, target, bg, Some(&text));
    assert!(
        (46..60).any(|x| (12..32).any(|y| after.pixel(x, y) == Some([240, 240, 255, 255]))),
        "expected fourth glyph pixels after clicking button to render 'AAAA'"
    );
}

#[test]
// 验证 TextInput 离屏渲染聚焦光标与键入字形.
fn pixel_text_input_caret_and_glyphs() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text = build_deterministic_text_system();
    let value = rt.enter(|| rt.root_scope().create_signal(String::new()));

    let bg = Color::from_rgb8(20, 20, 30);
    let fg = Color::from_rgb8(245, 245, 250);
    let caret_color = Color::from_rgb8(80, 220, 120);

    let tree = mount_root_view_with_text(&rt, &patches, &text, move || {
        container().background(bg).padding(10.0).child(
            text_input(value)
                .family(FontFamily::named("OpaleTest"))
                .font_size(20.0)
                .size(120.0, 40.0)
                .background(bg)
                .color(fg)
                .caret_color(caret_color),
        )
    });

    let win = WindowId::new(1);
    let mut engine = Engine::new();
    engine.add_window(win, tree, Viewport::new(PhysicalSize::new(140, 60), 1.0));

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(PhysicalSize::new(140, 60))
        .unwrap();

    engine.prepare_frame(win).unwrap();

    let mut commands = Vec::new();
    let [click_down, _] = pointer_click(win, 30.0, 30.0);
    rt.batch(|| {
        engine.handle_event(&click_down, &mut commands);
    });
    drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);

    let img_caret = render_frame(&mut engine, win, &mut renderer, target, bg, Some(&text));
    assert!(
        (16..34).any(|x| {
            (14..46).any(|y| {
                img_caret
                    .pixel(x, y)
                    .is_some_and(|px| px[1] > 180 && px[0] < 120)
            })
        }),
        "expected green caret pixels inside focused TextInput"
    );

    for ch in ["A", "A"] {
        let ev = PlatformEvent::KeyInput {
            window: win,
            event: KeyEvent {
                logical_key: LogicalKey::Character(ch.to_owned()),
                physical_key: PhysicalKey::KeyA,
                state: ElementState::Pressed,
                repeat: false,
                modifiers: Modifiers::default(),
                text: Some(ch.to_owned()),
            },
        };
        rt.batch(|| {
            engine.handle_event(&ev, &mut commands);
        });
        drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
    }
    assert_eq!(rt.enter(|| value.get()), "AA");

    let img_text = render_frame(&mut engine, win, &mut renderer, target, bg, Some(&text));
    assert!(
        (20..50).any(|x| (14..46).any(|y| img_text.pixel(x, y) == Some([245, 245, 250, 255]))),
        "expected rendered foreground glyph pixels after typing into TextInput"
    );
}

#[test]
// 验证 opacity 与 visible 修饰符在离屏渲染中的像素效果.
fn pixel_opacity_and_visible() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut alpha = rt.enter(|| rt.root_scope().create_signal(0.5_f32));
    let mut shown = rt.enter(|| rt.root_scope().create_signal(true));

    let tree = mount_root_view(&rt, &patches, move || {
        container().background(Color::BLACK).child(
            container()
                .size(40.0, 40.0)
                .background(Color::from_rgb8(255, 0, 0))
                .opacity(alpha)
                .visible(shown),
        )
    });

    let win = WindowId::new(1);
    let mut engine = Engine::new();
    engine.add_window(win, tree, Viewport::new(PhysicalSize::new(40, 40), 1.0));

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(PhysicalSize::new(40, 40))
        .unwrap();

    let half = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None)
        .pixel(20, 20)
        .unwrap();
    assert!(
        (120..=136).contains(&half[0]),
        "expected half-alpha red pixel, got {half:?}"
    );

    rt.batch(|| shown.set(false));
    drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
    assert_eq!(
        render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None).pixel(20, 20),
        Some([0, 0, 0, 255])
    );

    rt.batch(|| {
        alpha.set(1.0);
        shown.set(true);
    });
    drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
    assert_eq!(
        render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None).pixel(20, 20),
        Some([255, 0, 0, 255])
    );
}

#[test]
// 验证主题热切与 clip_rounded 圆角裁切在离屏渲染中的像素效果.
fn pixel_theme_swap_and_clip_rounded() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let mut is_dark = rt.enter(|| rt.root_scope().create_signal(true));

    let tree = mount_root_view(&rt, &patches, move || {
        theme_provider(
            move || Theme::for_dark(is_dark.get()),
            || {
                container().background(ColorToken::Backdrop).child(
                    container()
                        .size(60.0, 60.0)
                        .background(Color::from_rgb8(255, 0, 0))
                        .clip_rounded(20.0),
                )
            },
        )
    });

    let win = WindowId::new(1);
    let mut engine = Engine::new();
    engine.add_window(win, tree, Viewport::new(PhysicalSize::new(60, 60), 1.0));

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(PhysicalSize::new(60, 60))
        .unwrap();

    let img_dark = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);
    let dark_corner = img_dark.pixel(1, 1).unwrap();
    assert_eq!(img_dark.pixel(30, 30), Some([255, 0, 0, 255]));
    assert!(
        dark_corner[0] < 60 && dark_corner[1] < 60 && dark_corner[2] < 60,
        "expected clipped corner to show dark backdrop, got {dark_corner:?}"
    );

    rt.batch(|| is_dark.set(false));
    let touched = drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);
    assert!(touched.contains(DirtyFlags::PAINT));
    assert!(!touched.intersects(DirtyFlags::LAYOUT | DirtyFlags::SUBTREE_LAYOUT));

    let img_light = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);
    let light_corner = img_light.pixel(1, 1).unwrap();
    assert!(
        light_corner[0] > 200 && light_corner[1] > 200 && light_corner[2] > 200,
        "expected clipped corner to show light backdrop, got {light_corner:?}"
    );
}

#[test]
// 验证 ScrollView 滚动像素位移与覆盖式滚动条离屏渲染.
fn pixel_scroll_view_and_scrollbar() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    // 80x60 视口内放两块 80x60 色块 (上红下绿), 滚动 60px 后视口中心应由红变绿且右侧绘制覆盖式滚动条.
    let tree = mount_root_view(&rt, &patches, || {
        scroll_view(
            column()
                .child(
                    container()
                        .size(80.0, 60.0)
                        .background(Color::from_rgb8(255, 0, 0)),
                )
                .child(
                    container()
                        .size(80.0, 60.0)
                        .background(Color::from_rgb8(0, 255, 0)),
                ),
        )
        .size(80.0, 60.0)
    });

    let win = WindowId::new(1);
    let mut engine = Engine::new();
    engine.add_window(win, tree, Viewport::new(PhysicalSize::new(80, 60), 1.0));

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(PhysicalSize::new(80, 60))
        .unwrap();

    let img_top = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);
    assert_eq!(img_top.pixel(20, 30), Some([255, 0, 0, 255]));
    // 顶部状态下右侧滚动条滑块在 y=12 处叠加于红色之上, 像素不应仍是纯红.
    let bar_top = img_top.pixel(74, 12).unwrap();
    assert_ne!(
        bar_top,
        [255, 0, 0, 255],
        "expected overlay scrollbar thumb on top of red content"
    );

    let mut commands = Vec::new();
    let scroll_ev = PlatformEvent::Scroll {
        window: win,
        position: Point::new(20.0, 30.0),
        delta: ScrollDelta::Pixels { x: 0.0, y: -60.0 },
        modifiers: Modifiers::default(),
    };
    assert!(engine.handle_event(&scroll_ev, &mut commands));

    let img_bottom = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);
    assert_eq!(img_bottom.pixel(20, 30), Some([0, 255, 0, 255]));
    // 滚到底部后滚动条滑块移至下半段 (y=48), 叠加于绿色之上.
    let bar_bottom = img_bottom.pixel(74, 48).unwrap();
    assert_ne!(
        bar_bottom,
        [0, 255, 0, 255],
        "expected overlay scrollbar thumb to move to bottom half"
    );
}

#[test]
// 验证 Checkbox, Switch 与 Slider 交互后的离屏像素变化.
fn pixel_form_controls() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let checked = rt.enter(|| rt.root_scope().create_signal(false));
    let toggled = rt.enter(|| rt.root_scope().create_signal(false));
    let level = rt.enter(|| rt.root_scope().create_signal(0.0_f64));

    let tree = mount_root_view(&rt, &patches, move || {
        column()
            .gap(12.0)
            .padding(10.0)
            .child(checkbox(checked))
            .child(switch(toggled))
            .child(slider(level, 0.0..=100.0).width(120.0))
    });

    let win = WindowId::new(1);
    let mut engine = Engine::new();
    engine.add_window(win, tree, Viewport::new(PhysicalSize::new(160, 120), 1.0));

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(PhysicalSize::new(160, 120))
        .unwrap();

    let before = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);

    // 定位三个控件并点击/拖拽.
    let (cb_pt, sw_pt, sl_right) = {
        let t = engine.tree(win).unwrap();
        let root_box = t.children(t.root_id()).unwrap()[0];
        let col = t.children(root_box).unwrap()[0];
        let kids = t.children(col).unwrap();
        let cb_r = t.rect(kids[0]).unwrap();
        let sw_r = t.rect(kids[1]).unwrap();
        let sl_r = t.rect(kids[2]).unwrap();
        (
            cb_r.center(),
            sw_r.center(),
            Point::new(sl_r.x1 - 12.0, sl_r.center().y),
        )
    };

    let mut commands = Vec::new();
    rt.batch(|| {
        for pt in [cb_pt, sw_pt, sl_right] {
            for ev in pointer_click(win, pt.x, pt.y) {
                engine.handle_event(&ev, &mut commands);
            }
        }
    });
    drain_patches_until_quiescent(&rt, engine.tree_mut(win).unwrap(), &patches);

    assert!(rt.enter(|| checked.get_untracked()));
    assert!(rt.enter(|| toggled.get_untracked()));
    assert!(rt.enter(|| level.get_untracked()) > 80.0);

    let after = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);

    // 验证 Checkbox 内部, Switch 轨道与 Slider 轨道中段像素均发生明显变化.
    assert_ne!(
        before.pixel(cb_pt.x as u32, cb_pt.y as u32),
        after.pixel(cb_pt.x as u32, cb_pt.y as u32)
    );
    assert_ne!(
        before.pixel(sw_pt.x as u32, sw_pt.y as u32),
        after.pixel(sw_pt.x as u32, sw_pt.y as u32)
    );
    assert_ne!(
        before.pixel((sl_right.x - 40.0) as u32, sl_right.y as u32),
        after.pixel((sl_right.x - 40.0) as u32, sl_right.y as u32)
    );
}

#[test]
// 验证 TextArea 多行字形与溢出滚动条离屏渲染.
fn pixel_text_area_multiline() {
    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();
    let content = rt.enter(|| {
        rt.root_scope()
            .create_signal("LINE1\nLINE2\nLINE3\nLINE4\nLINE5".to_owned())
    });

    let tree = mount_root_view_with_text(&rt, &patches, &text_system, move || {
        text_area(content)
            .family(FontFamily::named("OpaleTest"))
            .font_size(18.0)
            .size(140.0, 64.0)
    });

    let win = WindowId::new(1);
    let mut engine = Engine::new();
    engine.add_window(win, tree, Viewport::new(PhysicalSize::new(140, 64), 1.0));

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(PhysicalSize::new(140, 64))
        .unwrap();

    let img = render_frame(
        &mut engine,
        win,
        &mut renderer,
        target,
        Color::BLACK,
        Some(&text_system),
    );
    let bg = Theme::dark().components.text_input.background.to_rgba8();
    let bg_px = [bg.r, bg.g, bg.b, bg.a];

    // 多行字形与右侧覆盖式滚动条均应产生不同于背景色的像素.
    let mut glyph_pixels = 0usize;
    for y in 10..52 {
        for x in 12..80 {
            if img.pixel(x, y) != Some(bg_px) {
                glyph_pixels += 1;
            }
        }
    }
    assert!(
        glyph_pixels > 40,
        "expected multi-line glyphs in TextArea, found {glyph_pixels} pixels"
    );

    let mut bar_pixels = 0usize;
    for y in 4..60 {
        for x in 130..138 {
            if img.pixel(x, y) != Some(bg_px) {
                bar_pixels += 1;
            }
        }
    }
    assert!(
        bar_pixels > 10,
        "expected overflow vertical scrollbar in TextArea, found {bar_pixels} pixels"
    );
}

#[test]
// 验证 LinearGradient 与四角独立圆角 rounded_radii 离屏渲染.
fn pixel_gradient_and_rounded_radii() {
    use opale::geometry::RoundedRectRadii;

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    // 80x40 盒子: 仅左上角圆角 18px (其余三角直角 0px), 水平红->蓝线性渐变.
    let tree = mount_root_view(&rt, &patches, || {
        container()
            .size(80.0, 40.0)
            .rounded_radii(RoundedRectRadii::new(18.0, 0.0, 0.0, 0.0))
            .gradient(LinearGradient::horizontal(
                Color::from_rgb8(255, 0, 0),
                Color::from_rgb8(0, 0, 255),
            ))
    });

    let win = WindowId::new(1);
    let mut engine = Engine::new();
    engine.add_window(win, tree, Viewport::new(PhysicalSize::new(80, 40), 1.0));

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(PhysicalSize::new(80, 40))
        .unwrap();

    let img = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);

    // 左上角 (1, 1) 被 18px 圆角裁空露出黑色底, 右上角 (78, 1) 保持直角呈蓝色.
    assert_eq!(img.pixel(1, 1), Some([0, 0, 0, 255]));
    let top_right = img.pixel(78, 1).unwrap();
    assert!(
        top_right[2] > 200 && top_right[0] < 40,
        "expected sharp blue top-right corner, got {top_right:?}"
    );

    // 水平渐变中段: 左侧偏红, 中间红蓝混合, 右侧偏蓝.
    let left = img.pixel(4, 20).unwrap();
    let mid = img.pixel(40, 20).unwrap();
    let right = img.pixel(76, 20).unwrap();
    assert!(left[0] > 200 && left[2] < 40, "left={left:?}");
    assert!(mid[0] > 80 && mid[2] > 80, "mid={mid:?}");
    assert!(right[2] > 200 && right[0] < 40, "right={right:?}");
}

#[test]
// 验证长列表 ScrollView 视口剔除在滚屏后仍渲染准确像素, 且 CpuRenderer::trim_idle 不破坏离屏读回.
fn pixel_scroll_culling_and_trim_idle() {
    use opale::view::{column, scroll_view};

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));

    let red = rgb(220, 40, 40);
    let green = rgb(40, 200, 60);
    let blue = rgb(40, 90, 230);

    let tree = mount_root_view(&rt, &patches, move || {
        scroll_view(column().children([
            container().size(80.0, 40.0).background(red),
            container().size(80.0, 40.0).background(green),
            container().size(80.0, 40.0).background(blue),
            container().size(80.0, 40.0).background(red),
        ]))
        .show_scrollbars(false)
        .size(80.0, 40.0)
    });

    let win = WindowId::new(1);
    let vp = Viewport::new(PhysicalSize::new(80, 40), 1.0);
    let mut engine = Engine::new();
    engine.add_window(win, tree, vp);

    let mut renderer = CpuRenderer::new();
    let target = renderer
        .create_offscreen(vp.physical_size())
        .expect("offscreen");

    // 初始视口显示第 0 块 (红色).
    let img0 = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);
    assert_eq!(img0.pixel(40, 20), Some([220, 40, 40, 255]));

    // 滚到第 2 块 (y=80..120, 蓝色), 确认原先被剔除的子项能正确进入视口并渲染.
    let mut commands = Vec::new();
    engine.handle_event(
        &PlatformEvent::Scroll {
            window: win,
            position: Point::new(40.0, 20.0),
            delta: ScrollDelta::Pixels { x: 0.0, y: -80.0 },
            modifiers: Modifiers::default(),
        },
        &mut commands,
    );
    let img2 = render_frame(&mut engine, win, &mut renderer, target, Color::BLACK, None);
    assert_eq!(img2.pixel(40, 20), Some([40, 90, 230, 255]));

    // 空闲收缩后离屏 Pixmap 内容必须保持完整可读.
    engine.trim_idle();
    rt.trim_idle();
    renderer.trim_idle();
    let after_trim = renderer.readback_rgba(target).expect("readback after trim");
    assert_eq!(after_trim.pixel(40, 20), Some([40, 90, 230, 255]));
}

#[test]
// 验证局部脏区增量光栅化在着色变更, 外阴影开关, 子树卸载, 滚动与 1.5x HiDPI 下与全帧渲染像素 100% 一致.
fn pixel_partial_damage_matches_full_render() {
    use opale::engine::sync_pending_fonts;
    use opale::style::BoxShadow;
    use opale::view::{column, label, row, scroll_view, show};
    use opale_render::{Frame, RenderTarget};

    let rt = ReactiveRuntime::new();
    let patches = Rc::new(RefCell::new(PatchQueue::new()));
    let text_system = build_deterministic_text_system();

    let (mut accent, mut shadowed, mut show_badge) = rt.enter(|| {
        (
            create_signal(rgb(210, 60, 60)),
            create_signal(true),
            create_signal(true),
        )
    });

    let tree = mount_root_view_with_text(&rt, &patches, &text_system, move || {
        column().gap(8.0).padding(12.0).children([
            row()
                .gap(12.0)
                .children([
                    container()
                        .size(44.0, 32.0)
                        .rounded(6.0)
                        .background(accent)
                        .shadow(move || {
                            if shadowed.get() {
                                BoxShadow::new(
                                    opale::geometry::Vec2::new(3.0, 4.0),
                                    8.0,
                                    rgba(0, 0, 0, 0.55),
                                )
                                .with_spread(2.0)
                            } else {
                                BoxShadow::new(opale::geometry::Vec2::ZERO, 0.0, Color::TRANSPARENT)
                            }
                        })
                        .into_any(),
                    show(
                        move || show_badge.get(),
                        move || {
                            container()
                                .size(36.0, 28.0)
                                .rounded(4.0)
                                .background(rgb(50, 180, 110))
                        },
                    )
                    .into_any(),
                    label("HiDPI")
                        .family(FontFamily::named("OpaleTest"))
                        .font_size(14.0)
                        .color(Color::WHITE)
                        .into_any(),
                ])
                .into_any(),
            scroll_view(column().children([
                container().size(120.0, 24.0).background(rgb(80, 90, 200)),
                container().size(120.0, 24.0).background(rgb(200, 140, 40)),
                container().size(120.0, 24.0).background(rgb(160, 60, 190)),
            ]))
            .show_scrollbars(true)
            .size(120.0, 36.0)
            .into_any(),
        ])
    });

    let win = WindowId::new(1);
    // 使用非整数 1.5x 缩放验证物理像素向外取整边界不出现残影或接缝.
    let vp = Viewport::new(PhysicalSize::new(360, 180), 1.5);
    let mut engine = Engine::new();
    engine.add_window(win, tree, vp);

    let mut renderer = CpuRenderer::new();
    assert!(renderer.capabilities().partial_damage);
    let partial_target = renderer
        .create_offscreen(vp.physical_size())
        .expect("partial offscreen");
    let full_target = renderer
        .create_offscreen(vp.physical_size())
        .expect("full offscreen");
    let clear = rgb(24, 28, 36);

    let verify_step = |step: &str,
                       engine: &mut Engine,
                       renderer: &mut CpuRenderer,
                       expect_partial: Option<bool>| {
        let prepared = engine
            .prepare_frame_with_damage(win)
            .expect("prepared frame");
        if let Some(want_partial) = expect_partial {
            assert_eq!(
                prepared.damage.is_some(),
                want_partial,
                "step {step}: unexpected damage={:?}",
                prepared.damage
            );
        }
        sync_pending_fonts(&text_system, renderer).expect("sync fonts");

        let partial_frame = Frame::new(
            prepared.scene,
            prepared.damage,
            prepared.viewport.scale_factor(),
            Some(clear),
        );
        let full_frame = Frame::new(
            prepared.scene,
            None,
            prepared.viewport.scale_factor(),
            Some(clear),
        );
        renderer
            .render(RenderTarget::Offscreen(partial_target), &partial_frame)
            .expect("partial render");
        renderer
            .render(RenderTarget::Offscreen(full_target), &full_frame)
            .expect("full render");

        let partial_img = renderer
            .readback_rgba(partial_target)
            .expect("partial readback");
        let full_img = renderer.readback_rgba(full_target).expect("full readback");
        if partial_img != full_img {
            let mut diffs = 0usize;
            let mut first = None;
            for y in 0..full_img.height() {
                for x in 0..full_img.width() {
                    let p = partial_img.pixel(x, y);
                    let f = full_img.pixel(x, y);
                    if p != f {
                        diffs += 1;
                        if first.is_none() {
                            first = Some((x, y, p, f));
                        }
                    }
                }
            }
            panic!(
                "step {step}: {diffs} pixels diverged (first={first:?}), damage={:?}",
                prepared.damage
            );
        }
    };

    // Frame 1: 首帧全绘.
    verify_step("initial", &mut engine, &mut renderer, Some(false));

    // Frame 2: 无改动干净帧 (Some(&[])).
    verify_step("clean", &mut engine, &mut renderer, Some(true));

    // Frame 3: 切换左侧圆角卡片颜色并关闭外阴影 -> 验证原外阴影羽化区被完全清除.
    rt.batch(|| {
        accent.set(rgb(60, 140, 240));
        shadowed.set(false);
    });
    engine.flush_window_with(win, &mut Vec::new(), |tree, viewport, cmds| {
        let touched = drain_patches_until_quiescent(&rt, tree, &patches);
        if !touched.is_empty() {
            tree.reconcile_interaction(win, viewport, cmds);
        }
        touched
    });
    verify_step(
        "color_and_shadow_off",
        &mut engine,
        &mut renderer,
        Some(true),
    );

    // Frame 4: 卸载 badge 分支 -> 验证被卸载区域无残留.
    rt.batch(|| show_badge.set(false));
    engine.flush_window_with(win, &mut Vec::new(), |tree, viewport, cmds| {
        let touched = drain_patches_until_quiescent(&rt, tree, &patches);
        if !touched.is_empty() {
            tree.reconcile_interaction(win, viewport, cmds);
        }
        touched
    });
    verify_step("remove_badge", &mut engine, &mut renderer, Some(true));

    // Frame 5: 滚动 ScrollView -> 验证局部视口与滚动条精确重绘.
    engine.handle_event(
        &PlatformEvent::Scroll {
            window: win,
            position: Point::new(40.0, 68.0),
            delta: ScrollDelta::Pixels { x: 0.0, y: -24.0 },
            modifiers: Modifiers::default(),
        },
        &mut Vec::new(),
    );
    verify_step("scroll_view", &mut engine, &mut renderer, Some(true));
}
