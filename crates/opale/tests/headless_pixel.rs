//! End-to-end headless offscreen pixel regression tests exercising the public `opale` API.

#![cfg(all(feature = "render-vello-cpu", feature = "text-parley"))]
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::rc::Rc;

use opale::engine::tree::DirtyFlags;
use opale::engine::{
    Engine, ParleyTextSystem, PatchQueue, PlatformEvent, SharedTextSystem,
    drain_patches_until_quiescent, mount_root_view, mount_root_view_with_text, shared_text_system,
    sync_pending_fonts,
};
use opale::event::{
    ElementState, KeyEvent, LogicalKey, Modifiers, PhysicalKey, PointerButton, PointerId,
    PointerType, ScrollDelta,
};
use opale::geometry::Point;
use opale::layout::Alignment;
use opale::prelude::*;
use opale::reactive::ReactiveRuntime;
use opale::style::{Theme, theme_provider};
use opale::text::FontFamily;
use opale::window::{PhysicalSize, Viewport, WindowId};
use opale_render::{Frame, OffscreenId, RenderTarget, Renderer, RgbaImage};
use opale_render_vello_cpu::CpuRenderer;

fn render_frame(
    engine: &mut Engine,
    win: WindowId,
    renderer: &mut CpuRenderer,
    target: OffscreenId,
    clear: Color,
    text: Option<&SharedTextSystem>,
) -> RgbaImage {
    let (scene, frame_vp) = engine.prepare_frame(win).unwrap();
    if let Some(text_sys) = text {
        sync_pending_fonts(text_sys, renderer).unwrap();
    }
    let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(clear));
    renderer
        .render(RenderTarget::Offscreen(target), &frame)
        .unwrap();
    renderer.readback_rgba(target).unwrap()
}

fn pointer_click(win: WindowId, x: f64, y: f64) -> [PlatformEvent; 2] {
    [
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
    ]
}

// 构造纯内存确定性 ASCII TrueType 字体 ("OpaleTest", 1000 UPEM, 可见字符 600 宽), 零系统字体依赖.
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
    assert!(system.register_font_bytes(out) >= 1);
    shared_text_system(system)
}

#[test]
fn headless_click_updates_signal_patches_tree_and_changes_offscreen_pixels() {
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
fn headless_click_updates_label_text_syncs_fonts_and_changes_offscreen_pixels() {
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
fn headless_text_input_renders_caret_and_typed_glyphs_offscreen() {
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
fn headless_opacity_and_visible_modifiers_change_offscreen_pixels() {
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
fn headless_theme_hot_swap_and_clip_rounded_change_offscreen_pixels() {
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
fn headless_scroll_view_shifts_pixels_and_renders_overlay_scrollbar() {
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
fn headless_checkbox_switch_and_slider_update_offscreen_pixels() {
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
fn headless_text_area_renders_multiline_glyphs_and_overflow_scrollbar() {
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
fn headless_linear_gradient_and_independent_rounded_radii_render_offscreen() {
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
