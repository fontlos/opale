#![allow(clippy::unwrap_used)]

use opale_render::{
    Frame, OffscreenId, RenderError, RenderTarget, Renderer, RgbaImage, SurfaceId, SurfaceSize,
};
use opale_scene::{
    Affine, BoxShadow, Color, ImageData, ImageId, Layer, Rect, RoundedRect, Scene, Vec2,
};
use vello_cpu::{Level, RenderSettings};

use crate::CpuRenderer;
use crate::pixel::pack_pixel;
use crate::surface::MAX_SURFACE_DIMENSION;

// 测试固定用 baseline + 单线程, 保证像素结果完全确定.
fn test_renderer() -> CpuRenderer {
    CpuRenderer::with_settings(RenderSettings {
        level: Level::baseline(),
        num_threads: 0,
    })
}

fn red() -> Color {
    Color::from_rgb8(255, 0, 0)
}

fn green() -> Color {
    Color::from_rgb8(0, 255, 0)
}

fn blue() -> Color {
    Color::from_rgb8(0, 0, 255)
}

fn expected_rgba(color: Color) -> [u8; 4] {
    let p = color.premultiply().to_rgba8();
    [p.r, p.g, p.b, p.a]
}

fn render_offscreen(
    renderer: &mut CpuRenderer,
    width: u32,
    height: u32,
    scale: f64,
    clear: Color,
    scene: &Scene,
) -> RgbaImage {
    let id = renderer
        .create_offscreen(SurfaceSize::new(width, height))
        .unwrap();
    let frame = Frame::new(scene, None, scale, Some(clear));
    renderer
        .render(RenderTarget::Offscreen(id), &frame)
        .unwrap();
    let image = renderer.readback_rgba(id).unwrap();
    renderer.destroy_offscreen(id);
    image
}

#[test]
fn offscreen_clear_fills_the_whole_target() {
    let mut renderer = test_renderer();
    let image = render_offscreen(&mut renderer, 32, 24, 1.0, red(), &Scene::new());

    assert_eq!(image.width(), 32);
    assert_eq!(image.height(), 24);
    assert!(
        image
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&px| px == expected_rgba(red()))
    );
}

#[test]
fn transparent_clear_zeroes_offscreen_target() {
    let mut renderer = test_renderer();
    let image = render_offscreen(&mut renderer, 4, 3, 1.0, Color::TRANSPARENT, &Scene::new());
    assert!(image.pixels().iter().all(|&b| b == 0));
}

#[test]
fn resize_offscreen_reallocates_target() {
    let mut renderer = test_renderer();
    let id = renderer.create_offscreen(SurfaceSize::new(10, 10)).unwrap();

    renderer
        .resize_offscreen(id, SurfaceSize::new(20, 30))
        .unwrap();

    let image = renderer.readback_rgba(id).unwrap();
    assert_eq!(image.width(), 20);
    assert_eq!(image.height(), 30);
}

#[test]
fn oversized_offscreen_is_clamped() {
    let mut renderer = test_renderer();
    let id = renderer
        .create_offscreen(SurfaceSize::new(u32::MAX, 1))
        .unwrap();

    let image = renderer.readback_rgba(id).unwrap();
    assert_eq!(image.width(), MAX_SURFACE_DIMENSION);
    assert_eq!(image.height(), 1);
}

#[test]
fn fill_rect_is_scaled_by_frame_scale_factor() {
    let mut renderer = test_renderer();
    let mut scene = Scene::new();
    scene.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), red());
    let image = render_offscreen(&mut renderer, 20, 20, 2.0, Color::TRANSPARENT, &scene);

    assert!(
        image
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&px| px == expected_rgba(red()))
    );
}

#[test]
fn rounded_rect_leaves_outer_corner_untouched_and_fills_interior() {
    let mut renderer = test_renderer();
    let mut scene = Scene::new();
    scene.fill_rounded_rect(RoundedRect::new(0.0, 0.0, 40.0, 40.0, 14.0), blue());

    let image = render_offscreen(&mut renderer, 40, 40, 1.0, Color::WHITE, &scene);

    // 左上角 (0, 0) 在圆角之外应保持白色背景, 中心 (20, 20) 应为纯蓝色.
    assert_eq!(image.pixel(0, 0), Some(expected_rgba(Color::WHITE)));
    assert_eq!(image.pixel(20, 20), Some(expected_rgba(blue())));
}

#[test]
fn stroke_rounded_rect_paints_border_without_filling_center() {
    let mut renderer = test_renderer();
    let mut scene = Scene::new();
    scene.stroke_rounded_rect(RoundedRect::new(4.0, 4.0, 36.0, 36.0, 6.0), 4.0, red());

    let image = render_offscreen(&mut renderer, 40, 40, 1.0, Color::WHITE, &scene);

    assert_eq!(image.pixel(20, 20), Some(expected_rgba(Color::WHITE)));
    assert_eq!(image.pixel(20, 4), Some(expected_rgba(red())));
}

#[test]
fn push_layer_clips_and_applies_group_opacity() {
    let mut renderer = test_renderer();
    let mut scene = Scene::new();
    scene.push_layer(Layer::clip_rect(Rect::new(10.0, 10.0, 30.0, 30.0)).with_opacity(0.5));
    scene.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0), red());
    scene.pop_layer();

    let image = render_offscreen(&mut renderer, 40, 40, 1.0, Color::BLACK, &scene);

    // 裁切区域外必须保持纯黑背景.
    assert_eq!(image.pixel(2, 2), Some(expected_rgba(Color::BLACK)));
    // 裁切区域内半透明红叠在黑底上, R 通道应接近 128.
    let center = image.pixel(20, 20).unwrap();
    assert!(
        (120..=136).contains(&center[0]),
        "expected half red, got {center:?}"
    );
    assert_eq!(center[1], 0);
    assert_eq!(center[2], 0);
}

#[test]
fn box_shadow_darkens_offset_pixels_around_box() {
    let mut renderer = test_renderer();
    let mut scene = Scene::new();
    let rrect = RoundedRect::new(12.0, 12.0, 36.0, 36.0, 6.0);
    scene.box_shadow(
        rrect,
        BoxShadow::new(Vec2::new(6.0, 6.0), 8.0, Color::from_rgba8(0, 0, 0, 180)),
    );
    scene.fill_rounded_rect(rrect, Color::WHITE);

    let image = render_offscreen(&mut renderer, 60, 60, 1.0, Color::WHITE, &scene);

    // 远离阴影的左上角保持纯白; 盒体右下方阴影偏移处应明显变暗.
    assert_eq!(image.pixel(2, 2), Some(expected_rgba(Color::WHITE)));
    let shadow_px = image.pixel(38, 38).unwrap();
    assert!(
        shadow_px[0] < 220,
        "expected darkened shadow pixel at (38, 38), got {shadow_px:?}"
    );
}

#[test]
fn draw_image_renders_uploaded_pixels_and_respects_drop() {
    let mut renderer = test_renderer();
    let image_id = ImageId::new(7);
    // 2x2 纯绿色图像.
    let green_bytes: Vec<u8> = [0, 255, 0, 255].repeat(4);
    let data = ImageData::new(2, 2, green_bytes).unwrap();
    renderer.upload_image(image_id, &data).unwrap();

    let mut scene = Scene::new();
    scene.draw_image(image_id, Rect::new(4.0, 4.0, 16.0, 16.0), 1.0);
    let rendered = render_offscreen(&mut renderer, 20, 20, 1.0, Color::BLACK, &scene);

    assert_eq!(rendered.pixel(0, 0), Some(expected_rgba(Color::BLACK)));
    assert_eq!(rendered.pixel(10, 10), Some(expected_rgba(green())));

    // drop_image 后再次绘制不会崩溃, 且区域保持清屏颜色.
    renderer.drop_image(image_id);
    let after_drop = render_offscreen(&mut renderer, 20, 20, 1.0, Color::BLACK, &scene);
    assert_eq!(after_drop.pixel(10, 10), Some(expected_rgba(Color::BLACK)));
}

#[test]
fn include_fragment_matches_direct_scene_pixel_for_pixel() {
    let mut renderer = test_renderer();

    let mut direct = Scene::new();
    direct.push_transform(Affine::translate((8.0, 6.0)));
    direct.fill_rounded_rect(RoundedRect::new(0.0, 0.0, 16.0, 16.0, 4.0), blue());
    let direct_img = render_offscreen(&mut renderer, 32, 32, 1.0, Color::WHITE, &direct);

    let mut sub = Scene::new();
    sub.fill_rounded_rect(RoundedRect::new(0.0, 0.0, 16.0, 16.0, 4.0), blue());
    let fragment = sub.into_fragment();

    let mut composed = Scene::new();
    composed.push_transform(Affine::translate((8.0, 6.0)));
    composed.include_fragment(fragment);
    let fragment_img = render_offscreen(&mut renderer, 32, 32, 1.0, Color::WHITE, &composed);

    assert_eq!(direct_img, fragment_img);
}

#[test]
fn pixel_pack_is_0rgb() {
    assert_eq!(pack_pixel(red().premultiply().to_rgba8()), 0x00FF_0000);
    assert_eq!(pack_pixel(Color::BLACK.premultiply().to_rgba8()), 0);
}

#[test]
fn present_reports_missing_softbuffer() {
    let mut renderer = test_renderer();
    let id = renderer.create_windowless_surface(SurfaceSize::new(1, 1));

    let error = renderer.present(id).unwrap_err();
    assert!(matches!(error, RenderError::Unsupported(_)));
}

#[test]
fn unknown_targets_are_reported() {
    let mut renderer = test_renderer();

    assert!(matches!(
        renderer.resize_surface(SurfaceId::new(999), SurfaceSize::new(1, 1)),
        Err(RenderError::SurfaceNotFound(_))
    ));
    assert!(matches!(
        renderer.readback_rgba(OffscreenId::new(999)),
        Err(RenderError::OffscreenNotFound(_))
    ));
}

#[test]
fn render_error_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<RenderError>();
}

#[test]
fn renderer_error_source_is_preserved() {
    let error = RenderError::backend(std::io::Error::other("boom"));
    assert!(std::error::Error::source(&error).is_some());
}
