//! Backend-agnostic conformance test suite verifying the [`Renderer`] contract.
//!
//! Any concrete rendering backend implementing [`Renderer`] with
//! `capabilities().offscreen_readback == true` can run [`run_renderer_conformance_suite`]
//! to validate color/blending, primitives, shadows, images, glyphs, layers,
//! zero-size lifecycle, HiDPI scaling, and partial damage consistency.

#![allow(clippy::unwrap_used)]

use integration_tests::deterministic_test_font_bytes;
use opale_platform::window::PhysicalSize;
use opale_render::{Frame, OffscreenId, RenderError, RenderTarget, Renderer, RgbaImage};
use opale_scene::color::{rgb, rgba};
use opale_scene::resource::{FontData, FontId, ImageData, ImageId, PositionedGlyph};
use opale_scene::{
    Affine, BezPath, BoxShadow, Color, ColorStop, Fill, Gradient, ImageQuality, Layer, Point, Rect,
    RoundedRect, RoundedRectRadii, Scene, Stroke, Vec2,
};
use opale_text::{FontFamily, TextStyle, TextSystem};
use opale_text_parley::ParleyTextSystem;

fn render_offscreen<R: Renderer>(
    renderer: &mut R,
    id: OffscreenId,
    scene: &Scene,
    damage: Option<&[Rect]>,
    scale: f64,
    clear: Option<Color>,
) -> RgbaImage {
    let frame = Frame::new(scene, damage, scale, clear);
    renderer
        .render(RenderTarget::Offscreen(id), &frame)
        .expect("offscreen render should succeed");
    renderer
        .readback_rgba(id)
        .expect("offscreen readback should succeed")
}

fn check_clear_and_no_ghosting<R: Renderer>(renderer: &mut R) {
    let target = renderer
        .create_offscreen(PhysicalSize::new(32, 32))
        .expect("create offscreen");

    // 1. 显式清屏色精确填充.
    let empty = Scene::new();
    let solid = render_offscreen(renderer, target, &empty, None, 1.0, Some(rgb(12, 34, 56)));
    assert_eq!(solid.pixel(0, 0), Some([12, 34, 56, 255]));
    assert_eq!(solid.pixel(31, 31), Some([12, 34, 56, 255]));

    // 2. clear = None 时必须清为透明黑, 不残留上一帧像素.
    let cleared = render_offscreen(renderer, target, &empty, None, 1.0, None);
    assert_eq!(cleared.pixel(0, 0), Some([0, 0, 0, 0]));
    assert_eq!(cleared.pixel(16, 16), Some([0, 0, 0, 0]));

    renderer.destroy_offscreen(target);
}

fn check_rects_radii_and_stroke<R: Renderer>(renderer: &mut R) {
    let target = renderer
        .create_offscreen(PhysicalSize::new(64, 48))
        .expect("create offscreen");

    let mut scene = Scene::new();
    scene.fill_rect(Rect::new(2.0, 2.0, 20.0, 20.0), rgb(200, 40, 40));

    // 左上圆角 12px, 右上直角 0px, 验证独立四角半径.
    let rrect = RoundedRect::from_rect(
        Rect::new(24.0, 4.0, 60.0, 40.0),
        RoundedRectRadii::new(12.0, 0.0, 12.0, 0.0),
    );
    scene.fill_rounded_rect(rrect, rgb(40, 120, 220));
    // 线宽 0 不应绘制; 线宽 2 应描绘边框.
    scene.stroke_rounded_rect(rrect, 0.0, rgb(255, 255, 0));
    scene.stroke_rounded_rect(
        RoundedRect::from_rect(Rect::new(4.0, 26.0, 20.0, 42.0), 0.0),
        2.0,
        rgb(50, 220, 80),
    );

    let img = render_offscreen(renderer, target, &scene, None, 1.0, Some(Color::BLACK));
    assert_eq!(img.pixel(10, 10), Some([200, 40, 40, 255]));
    // 圆角外侧 (25, 5) 保持黑色, 直角内侧 (58, 5) 为蓝色.
    assert_eq!(img.pixel(25, 5), Some([0, 0, 0, 255]));
    assert_eq!(img.pixel(58, 5), Some([40, 120, 220, 255]));
    // 描边矩形边框像素为绿色, 内部空心保持黑色.
    let border_px = img.pixel(4, 34).unwrap();
    assert!(
        border_px[1] > 180,
        "expected green stroke, got {border_px:?}"
    );
    assert_eq!(img.pixel(12, 34), Some([0, 0, 0, 255]));

    renderer.destroy_offscreen(target);
}

fn check_linear_gradient<R: Renderer>(renderer: &mut R) {
    let target = renderer
        .create_offscreen(PhysicalSize::new(64, 24))
        .expect("create offscreen");

    let mut scene = Scene::new();
    let grad = Gradient::new_linear(Point::new(0.0, 0.0), Point::new(64.0, 0.0)).with_stops([
        ColorStop::from((0.0, rgb(255, 0, 0))),
        ColorStop::from((1.0, rgb(0, 0, 255))),
    ]);
    scene.fill_rect(Rect::new(0.0, 0.0, 64.0, 24.0), grad);

    let img = render_offscreen(renderer, target, &scene, None, 1.0, Some(Color::BLACK));
    let left = img.pixel(2, 12).unwrap();
    let mid = img.pixel(32, 12).unwrap();
    let right = img.pixel(61, 12).unwrap();
    assert!(left[0] > 220 && left[2] < 30, "left={left:?}");
    assert!(mid[0] > 90 && mid[2] > 90, "mid={mid:?}");
    assert!(right[2] > 220 && right[0] < 30, "right={right:?}");

    renderer.destroy_offscreen(target);
}

fn check_box_shadow_outer_and_inset<R: Renderer>(renderer: &mut R) {
    let target = renderer
        .create_offscreen(PhysicalSize::new(96, 48))
        .expect("create offscreen");

    let mut scene = Scene::new();
    // 左侧: 模糊外阴影; 右侧: 零模糊锐利外阴影 + 内阴影.
    let left_box = RoundedRect::from_rect(Rect::new(12.0, 10.0, 36.0, 30.0), 4.0);
    scene.box_shadow(
        left_box,
        BoxShadow::new(Vec2::new(2.0, 3.0), 8.0, rgba(0, 0, 0, 0.7)),
    );
    scene.fill_rounded_rect(left_box, Color::WHITE);

    let right_box = RoundedRect::from_rect(Rect::new(56.0, 10.0, 84.0, 30.0), 4.0);
    scene.fill_rounded_rect(right_box, Color::WHITE);
    scene.box_shadow(
        right_box,
        BoxShadow::new(Vec2::new(0.0, 3.0), 4.0, rgba(0, 0, 0, 0.6)).with_inset(true),
    );

    let img = render_offscreen(renderer, target, &scene, None, 1.0, Some(Color::WHITE));
    // 左侧盒下方应被外阴影压暗, 远端背景保持纯白.
    let outer_shadow = img.pixel(24, 34).unwrap();
    assert!(
        outer_shadow[0] < 245,
        "expected outer shadow darkening below box, got {outer_shadow:?}"
    );
    assert_eq!(img.pixel(0, 0), Some([255, 255, 255, 255]));

    // 右侧盒外侧上方保持纯白 (内阴影不得溢出盒外), 内部顶边应被内阴影压暗.
    assert_eq!(img.pixel(70, 6), Some([255, 255, 255, 255]));
    let inset_px = img.pixel(70, 11).unwrap();
    assert!(
        inset_px[0] < 245,
        "expected inset shadow darkening inside top edge, got {inset_px:?}"
    );

    renderer.destroy_offscreen(target);
}

fn check_paths<R: Renderer>(renderer: &mut R) {
    let target = renderer
        .create_offscreen(PhysicalSize::new(64, 48))
        .expect("create offscreen");

    let mut tri = BezPath::new();
    tri.move_to((8.0, 40.0));
    tri.line_to((24.0, 8.0));
    tri.line_to((40.0, 40.0));
    tri.close_path();

    let mut line = BezPath::new();
    line.move_to((48.0, 8.0));
    line.line_to((48.0, 40.0));

    let mut scene = Scene::new();
    scene.fill_path_with_rule(tri, Fill::EvenOdd, rgb(220, 180, 40));
    scene.stroke_path(line, Stroke::new(4.0), rgb(40, 220, 200));

    let img = render_offscreen(renderer, target, &scene, None, 1.0, Some(Color::BLACK));
    assert_eq!(img.pixel(24, 30), Some([220, 180, 40, 255]));
    assert_eq!(img.pixel(4, 4), Some([0, 0, 0, 255]));
    assert_eq!(img.pixel(48, 24), Some([40, 220, 200, 255]));

    renderer.destroy_offscreen(target);
}

fn check_images_and_quality<R: Renderer>(renderer: &mut R) {
    let target = renderer
        .create_offscreen(PhysicalSize::new(40, 40))
        .expect("create offscreen");

    // 2x1 直通 RGBA8 棋盘: 左红 (半透明 128), 右蓝 (不透明 255).
    let img_id = ImageId::new(42);
    let data = ImageData::new(2, 1, vec![255, 0, 0, 128, 0, 0, 255, 255]).unwrap();
    renderer.upload_image(img_id, &data).expect("upload image");

    let mut scene = Scene::new();
    scene.draw_image_with(
        img_id,
        Rect::new(0.0, 0.0, 40.0, 40.0),
        1.0,
        ImageQuality::Low,
    );
    let out = render_offscreen(renderer, target, &scene, None, 1.0, None);
    // 左半区直通 (255, 0, 0, 128) 转预乘后应约等于 (128, 0, 0, 128); 右半区为纯蓝.
    let left = out.pixel(5, 20).unwrap();
    assert!(
        left[0].abs_diff(128) <= 1 && left[3] == 128,
        "expected premul red, got {left:?}"
    );
    assert_eq!(out.pixel(35, 20), Some([0, 0, 255, 255]));

    // 替换同 ImageId 后应呈现新图像; drop_image 与未知 ID 安全跳过不 panic.
    let green = ImageData::new(1, 1, vec![0, 255, 0, 255]).unwrap();
    renderer
        .upload_image(img_id, &green)
        .expect("replace image");
    let replaced = render_offscreen(renderer, target, &scene, None, 1.0, Some(Color::BLACK));
    assert_eq!(replaced.pixel(20, 20), Some([0, 255, 0, 255]));

    renderer.drop_image(img_id);
    renderer.drop_image(ImageId::new(9999));
    let dropped = render_offscreen(renderer, target, &scene, None, 1.0, Some(Color::BLACK));
    assert_eq!(dropped.pixel(20, 20), Some([0, 0, 0, 255]));

    renderer.destroy_offscreen(target);
}

fn check_glyphs_and_font_validation<R: Renderer>(renderer: &mut R) {
    // 损坏字体字节必须返回 InvalidFontData.
    let bad_font = FontData::new(vec![1, 2, 3, 4], 0).unwrap();
    assert!(matches!(
        renderer.upload_font(FontId::new(999), &bad_font),
        Err(RenderError::InvalidFontData(_))
    ));

    let mut text = ParleyTextSystem::empty();
    assert!(text.register_font_bytes(deterministic_test_font_bytes()) >= 1);
    let style = TextStyle::default()
        .with_family(FontFamily::named("OpaleTest"))
        .with_font_size(20.0);
    let layout = text.layout_display("Hi", &style, None);
    let fonts = text.drain_pending_fonts();
    assert!(!fonts.is_empty());
    for (id, data) in &fonts {
        renderer.upload_font(*id, data).expect("upload valid TTF");
    }

    let target = renderer
        .create_offscreen(PhysicalSize::new(64, 32))
        .expect("create offscreen");
    let mut scene = Scene::new();
    layout.paint(&mut scene, Point::new(4.0, 4.0), Color::WHITE);
    let img = render_offscreen(renderer, target, &scene, None, 1.0, Some(Color::BLACK));

    let lit_pixels = img
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 200 && px[1] > 200 && px[2] > 200)
        .count();
    assert!(
        lit_pixels >= 20,
        "expected rasterized glyph pixels, got {lit_pixels}"
    );

    // 卸载字体及引用未知 FontId 必须安全跳过.
    for (id, _) in &fonts {
        renderer.drop_font(*id);
    }
    renderer.drop_font(FontId::new(8888));
    let mut unknown = Scene::new();
    unknown.draw_glyph_run(
        FontId::new(8888),
        16.0,
        &[PositionedGlyph {
            id: 2,
            x: 0.0,
            y: 12.0,
        }],
        Color::WHITE,
    );
    let cleared = render_offscreen(renderer, target, &unknown, None, 1.0, Some(Color::BLACK));
    assert_eq!(cleared.pixel(4, 10), Some([0, 0, 0, 255]));

    renderer.destroy_offscreen(target);
}

fn check_layers_and_fragments<R: Renderer>(renderer: &mut R) {
    let target = renderer
        .create_offscreen(PhysicalSize::new(48, 48))
        .expect("create offscreen");

    // 构造嵌套片段并验证组透明度, 矩形裁切与外部平移组合.
    let mut frag_scene = Scene::new();
    frag_scene.fill_rect(Rect::new(0.0, 0.0, 30.0, 30.0), rgb(255, 0, 0));
    let fragment = frag_scene.into_fragment();

    let mut scene = Scene::new();
    scene.push_clip_rect(Rect::new(10.0, 10.0, 30.0, 30.0));
    scene.push_layer(Layer::new().with_opacity(0.5));
    scene.push_transform(Affine::translate((5.0, 5.0)));
    scene.include_fragment(fragment);
    scene.pop_transform();
    scene.pop_layer();
    scene.pop_layer();
    // 多余的 pop_layer 不应影响场景有效性.
    assert!(!scene.pop_layer());

    let img = render_offscreen(renderer, target, &scene, None, 1.0, Some(Color::BLACK));
    // 裁切外 (6, 6) 保持黑; 裁切内 (15, 15) 约 50% 红色叠加黑色.
    assert_eq!(img.pixel(6, 6), Some([0, 0, 0, 255]));
    let inside = img.pixel(15, 15).unwrap();
    assert!(
        inside[0].abs_diff(128) <= 2 && inside[1] == 0 && inside[2] == 0,
        "expected ~50% red inside opacity+clip layer, got {inside:?}"
    );

    renderer.destroy_offscreen(target);
}

fn check_zero_size_and_resize<R: Renderer>(renderer: &mut R) {
    for (w, h) in [(0, 0), (0, 16), (16, 0)] {
        let id = renderer
            .create_offscreen(PhysicalSize::new(w, h))
            .expect("zero-sized offscreen must succeed");
        let empty_img =
            render_offscreen(renderer, id, &Scene::new(), None, 1.0, Some(Color::WHITE));
        assert_eq!((empty_img.width(), empty_img.height()), (w, h));
        assert!(empty_img.pixels().is_empty());
        renderer.destroy_offscreen(id);
    }

    let id = renderer
        .create_offscreen(PhysicalSize::new(16, 16))
        .expect("create offscreen");
    renderer
        .resize_offscreen(id, PhysicalSize::new(32, 24))
        .expect("resize up");
    let resized = render_offscreen(renderer, id, &Scene::new(), None, 1.0, Some(rgb(9, 8, 7)));
    assert_eq!((resized.width(), resized.height()), (32, 24));
    assert_eq!(resized.pixel(31, 23), Some([9, 8, 7, 255]));
    renderer.destroy_offscreen(id);

    assert!(matches!(
        renderer.readback_rgba(id),
        Err(RenderError::OffscreenNotFound(_))
    ));
}

fn check_scale_factor_and_fallback<R: Renderer>(renderer: &mut R) {
    let target = renderer
        .create_offscreen(PhysicalSize::new(40, 40))
        .expect("create offscreen");

    let mut scene = Scene::new();
    scene.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::WHITE);

    // 2.0x 缩放: 逻辑 10x10 覆盖物理 20x20.
    let hidpi = render_offscreen(renderer, target, &scene, None, 2.0, Some(Color::BLACK));
    assert_eq!(hidpi.pixel(18, 18), Some([255, 255, 255, 255]));
    assert_eq!(hidpi.pixel(22, 22), Some([0, 0, 0, 255]));

    // 非法缩放因子 (0.0 / NaN) 回退至 1.0x.
    for invalid in [0.0, -2.0, f64::NAN] {
        let fallback =
            render_offscreen(renderer, target, &scene, None, invalid, Some(Color::BLACK));
        assert_eq!(fallback.pixel(8, 8), Some([255, 255, 255, 255]));
        assert_eq!(fallback.pixel(12, 12), Some([0, 0, 0, 255]));
    }

    renderer.destroy_offscreen(target);
}

fn check_partial_damage_contract<R: Renderer>(renderer: &mut R) {
    if !renderer.capabilities().partial_damage {
        return;
    }

    let size = PhysicalSize::new(90, 60);
    let partial = renderer.create_offscreen(size).expect("partial target");
    let full = renderer.create_offscreen(size).expect("full target");
    let clear = rgb(16, 20, 28);

    // 帧 1: 全量渲染左右两个圆角矩形 (1.5x HiDPI).
    let mut scene1 = Scene::new();
    scene1.fill_rounded_rect(
        RoundedRect::from_rect(Rect::new(4.0, 4.0, 24.0, 24.0), 4.0),
        rgb(220, 50, 50),
    );
    scene1.fill_rounded_rect(
        RoundedRect::from_rect(Rect::new(34.0, 4.0, 54.0, 24.0), 4.0),
        rgb(50, 180, 90),
    );
    let init_p = render_offscreen(renderer, partial, &scene1, None, 1.5, Some(clear));
    let init_f = render_offscreen(renderer, full, &scene1, None, 1.5, Some(clear));
    assert_eq!(init_p, init_f);

    // 帧 2: 空脏区 Some(&[]) 必须保持原有像素丝毫不变 (即便传入不同的 scene/clear).
    let noop = render_offscreen(
        renderer,
        partial,
        &Scene::new(),
        Some(&[]),
        1.5,
        Some(Color::WHITE),
    );
    assert_eq!(noop, init_p);

    // 帧 3: 仅更新左侧圆角矩形颜色, 局部脏区覆盖左侧 (4..24, 4..24), 必须与全帧渲染完全等价.
    let mut scene2 = Scene::new();
    scene2.fill_rounded_rect(
        RoundedRect::from_rect(Rect::new(4.0, 4.0, 24.0, 24.0), 4.0),
        rgb(40, 110, 230),
    );
    scene2.fill_rounded_rect(
        RoundedRect::from_rect(Rect::new(34.0, 4.0, 54.0, 24.0), 4.0),
        rgb(50, 180, 90),
    );
    let dmg = [Rect::new(4.0, 4.0, 24.0, 24.0)];
    let next_p = render_offscreen(renderer, partial, &scene2, Some(&dmg), 1.5, Some(clear));
    let next_f = render_offscreen(renderer, full, &scene2, None, 1.5, Some(clear));
    assert_eq!(next_p, next_f);

    renderer.destroy_offscreen(partial);
    renderer.destroy_offscreen(full);
}

/// Run the full backend-agnostic conformance suite against any [`Renderer`]
/// supporting offscreen pixel readback.
pub fn run_renderer_conformance_suite<R: Renderer>(renderer: &mut R) {
    assert!(
        renderer.capabilities().offscreen_readback,
        "conformance suite requires offscreen_readback capability"
    );
    check_clear_and_no_ghosting(renderer);
    check_rects_radii_and_stroke(renderer);
    check_linear_gradient(renderer);
    check_box_shadow_outer_and_inset(renderer);
    check_paths(renderer);
    check_images_and_quality(renderer);
    check_glyphs_and_font_validation(renderer);
    check_layers_and_fragments(renderer);
    check_zero_size_and_resize(renderer);
    check_scale_factor_and_fallback(renderer);
    check_partial_damage_contract(renderer);
}

#[test]
// 验证 CpuRenderer 全面符合 Opale 跨后端渲染契约.
fn cpu_renderer_conformance() {
    let mut renderer = opale_render_vello_cpu::CpuRenderer::new();
    assert!(!renderer.capabilities().transparent_surface);
    run_renderer_conformance_suite(&mut renderer);
}
