#![allow(clippy::unwrap_used)]

use opale_render::{
    Frame, OffscreenId, PhysicalSize, RenderError, RenderTarget, Renderer, RgbaImage, SurfaceId,
};
use opale_scene::resource::{
    FontData, FontId, GlyphRunOptions, ImageData, ImageId, PositionedGlyph,
};
use opale_scene::{Affine, BoxShadow, Color, Layer, Rect, RoundedRect, Scene, Vec2};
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
        .create_offscreen(PhysicalSize::new(width, height))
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
    let id = renderer
        .create_offscreen(PhysicalSize::new(10, 10))
        .unwrap();

    renderer
        .resize_offscreen(id, PhysicalSize::new(20, 30))
        .unwrap();

    let image = renderer.readback_rgba(id).unwrap();
    assert_eq!(image.width(), 20);
    assert_eq!(image.height(), 30);
}

#[test]
fn oversized_offscreen_is_rejected_consistently_with_capabilities() {
    let mut renderer = test_renderer();
    let oversized = PhysicalSize::new(MAX_SURFACE_DIMENSION + 1, 1);
    assert!(matches!(
        renderer.create_offscreen(oversized),
        Err(RenderError::InvalidSurfaceSize(sz)) if sz == oversized
    ));
}

#[test]
fn render_without_clear_does_not_ghost_previous_frame_pixels() {
    let mut renderer = test_renderer();
    let id = renderer
        .create_offscreen(PhysicalSize::new(20, 20))
        .unwrap();

    let mut first = Scene::new();
    first.fill_rect(Rect::new(0.0, 0.0, 20.0, 20.0), red());
    renderer
        .render(
            RenderTarget::Offscreen(id),
            &Frame::new(&first, None, 1.0, None),
        )
        .unwrap();

    // 第二帧缩小绘制区域且 clear = None, 区域外必须清零为透明黑而非残留上一帧红色像素.
    let mut second = Scene::new();
    second.fill_rect(Rect::new(0.0, 0.0, 8.0, 8.0), blue());
    renderer
        .render(
            RenderTarget::Offscreen(id),
            &Frame::new(&second, None, 1.0, None),
        )
        .unwrap();

    let image = renderer.readback_rgba(id).unwrap();
    assert_eq!(image.pixel(4, 4), Some(expected_rgba(blue())));
    assert_eq!(image.pixel(15, 15), Some([0, 0, 0, 0]));
    renderer.destroy_offscreen(id);
}

#[test]
fn upload_image_rejects_dimensions_above_max_surface_limit() {
    let mut renderer = test_renderer();
    let too_wide = MAX_SURFACE_DIMENSION + 1;
    let img = ImageData::new(too_wide, 1, vec![0; (too_wide as usize) * 4]).unwrap();

    assert!(matches!(
        renderer.upload_image(ImageId::new(1), &img),
        Err(RenderError::InvalidImageSize(sz)) if sz == PhysicalSize::new(too_wide, 1)
    ));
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
fn inset_box_shadow_darkens_inner_edge_without_leaking_outside() {
    let mut renderer = test_renderer();
    let mut scene = Scene::new();
    let rrect = RoundedRect::new(10.0, 10.0, 50.0, 50.0, 6.0);
    scene.fill_rounded_rect(rrect, Color::WHITE);
    scene.box_shadow(
        rrect,
        BoxShadow::new(Vec2::new(4.0, 4.0), 8.0, Color::from_rgba8(0, 0, 0, 200)).with_inset(true),
    );

    let image = render_offscreen(&mut renderer, 60, 60, 1.0, Color::WHITE, &scene);

    // 盒体外侧必须保持纯白; 盒体左上内缘应被内阴影压暗; 盒体中心保持较亮.
    assert_eq!(image.pixel(2, 2), Some(expected_rgba(Color::WHITE)));
    let inner_edge = image.pixel(12, 12).unwrap();
    let center = image.pixel(30, 30).unwrap();
    assert!(
        inner_edge[0] < 200,
        "expected darkened inset edge at (12, 12), got {inner_edge:?}"
    );
    assert!(
        center[0] > inner_edge[0],
        "expected brighter center {center:?} than inset edge {inner_edge:?}"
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
    let id = renderer.create_windowless_surface(PhysicalSize::new(1, 1));

    let error = renderer.present(id).unwrap_err();
    assert!(matches!(error, RenderError::Unsupported(_)));
}

#[test]
fn unknown_targets_are_reported() {
    let mut renderer = test_renderer();

    assert!(matches!(
        renderer.resize_surface(SurfaceId::new(999), PhysicalSize::new(1, 1)),
        Err(RenderError::SurfaceNotFound(_))
    ));
    assert!(matches!(
        renderer.readback_rgba(OffscreenId::new(999)),
        Err(RenderError::OffscreenNotFound(_))
    ));
}

// 构造最小合法 TrueType 字体 (1000 UPEM):
// - glyph 0 (.notdef): 空轮廓
// - glyph 1: 实心矩形 [100..900, 0..800] (Y 向上)
// 纯内存确定性数据, 无外部文件与系统字体依赖.
fn build_minimal_test_ttf() -> Vec<u8> {
    let mut head = Vec::with_capacity(54);
    head.extend_from_slice(&1u16.to_be_bytes()); // majorVersion
    head.extend_from_slice(&0u16.to_be_bytes()); // minorVersion
    head.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // fontRevision
    head.extend_from_slice(&0u32.to_be_bytes()); // checkSumAdjustment
    head.extend_from_slice(&0x5F0F_3CF5u32.to_be_bytes()); // magicNumber
    head.extend_from_slice(&0u16.to_be_bytes()); // flags
    head.extend_from_slice(&1000u16.to_be_bytes()); // unitsPerEm
    head.extend_from_slice(&0i64.to_be_bytes()); // created
    head.extend_from_slice(&0i64.to_be_bytes()); // modified
    head.extend_from_slice(&0i16.to_be_bytes()); // xMin
    head.extend_from_slice(&0i16.to_be_bytes()); // yMin
    head.extend_from_slice(&1000i16.to_be_bytes()); // xMax
    head.extend_from_slice(&800i16.to_be_bytes()); // yMax
    head.extend_from_slice(&0u16.to_be_bytes()); // macStyle
    head.extend_from_slice(&8u16.to_be_bytes()); // lowestRecPPEM
    head.extend_from_slice(&2i16.to_be_bytes()); // fontDirectionHint
    head.extend_from_slice(&1i16.to_be_bytes()); // indexToLocFormat (long 32-bit offsets)
    head.extend_from_slice(&0i16.to_be_bytes()); // glyphDataFormat

    let mut hhea = Vec::with_capacity(36);
    hhea.extend_from_slice(&1u16.to_be_bytes()); // majorVersion
    hhea.extend_from_slice(&0u16.to_be_bytes()); // minorVersion
    hhea.extend_from_slice(&800i16.to_be_bytes()); // ascender
    hhea.extend_from_slice(&(-200i16).to_be_bytes()); // descender
    hhea.extend_from_slice(&0i16.to_be_bytes()); // lineGap
    hhea.extend_from_slice(&1000u16.to_be_bytes()); // advanceWidthMax
    hhea.extend_from_slice(&0i16.to_be_bytes()); // minLeftSideBearing
    hhea.extend_from_slice(&0i16.to_be_bytes()); // minRightSideBearing
    hhea.extend_from_slice(&900i16.to_be_bytes()); // xMaxExtent
    hhea.extend_from_slice(&1i16.to_be_bytes()); // caretSlopeRise
    hhea.extend_from_slice(&0i16.to_be_bytes()); // caretSlopeRun
    hhea.extend_from_slice(&0i16.to_be_bytes()); // caretOffset
    hhea.extend_from_slice(&[0u8; 8]); // reserved
    hhea.extend_from_slice(&0i16.to_be_bytes()); // metricDataFormat
    hhea.extend_from_slice(&2u16.to_be_bytes()); // numberOfHMetrics

    let mut hmtx = Vec::with_capacity(8);
    hmtx.extend_from_slice(&500u16.to_be_bytes()); // glyph 0 advance
    hmtx.extend_from_slice(&0i16.to_be_bytes()); // glyph 0 lsb
    hmtx.extend_from_slice(&1000u16.to_be_bytes()); // glyph 1 advance
    hmtx.extend_from_slice(&100i16.to_be_bytes()); // glyph 1 lsb

    let mut maxp = Vec::with_capacity(32);
    maxp.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // version 1.0
    maxp.extend_from_slice(&2u16.to_be_bytes()); // numGlyphs
    maxp.extend_from_slice(&4u16.to_be_bytes()); // maxPoints
    maxp.extend_from_slice(&1u16.to_be_bytes()); // maxContours
    maxp.extend_from_slice(&[0u8; 22]);

    // glyph 1: (100, 0) -> (100, 800) -> (900, 800) -> (900, 0)
    let mut glyf = Vec::with_capacity(34);
    glyf.extend_from_slice(&1i16.to_be_bytes()); // numberOfContours
    glyf.extend_from_slice(&100i16.to_be_bytes()); // xMin
    glyf.extend_from_slice(&0i16.to_be_bytes()); // yMin
    glyf.extend_from_slice(&900i16.to_be_bytes()); // xMax
    glyf.extend_from_slice(&800i16.to_be_bytes()); // yMax
    glyf.extend_from_slice(&3u16.to_be_bytes()); // endPtsOfContours[0]
    glyf.extend_from_slice(&0u16.to_be_bytes()); // instructionLength
    glyf.extend_from_slice(&[0x01, 0x01, 0x01, 0x01]); // flags: on-curve, 16-bit deltas
    for dx in [100i16, 0, 800, 0] {
        glyf.extend_from_slice(&dx.to_be_bytes());
    }
    for dy in [0i16, 800, 0, -800] {
        glyf.extend_from_slice(&dy.to_be_bytes());
    }

    let mut loca = Vec::with_capacity(12);
    loca.extend_from_slice(&0u32.to_be_bytes());
    loca.extend_from_slice(&0u32.to_be_bytes());
    loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());

    // 表目录必须按 4 字节 tag 字典序排列.
    let tables: [([u8; 4], &[u8]); 6] = [
        (*b"glyf", &glyf),
        (*b"head", &head),
        (*b"hhea", &hhea),
        (*b"hmtx", &hmtx),
        (*b"loca", &loca),
        (*b"maxp", &maxp),
    ];

    let num_tables = tables.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&64u16.to_be_bytes()); // searchRange
    out.extend_from_slice(&2u16.to_be_bytes()); // entrySelector
    out.extend_from_slice(&32u16.to_be_bytes()); // rangeShift

    let mut offset = 12u32 + u32::from(num_tables) * 16;
    for (tag, data) in &tables {
        let len = data.len() as u32;
        out.extend_from_slice(tag);
        out.extend_from_slice(&0u32.to_be_bytes()); // checkSum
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

    out
}

#[test]
fn upload_font_rejects_invalid_header_and_out_of_range_index() {
    let mut renderer = test_renderer();
    let bad = FontData::new(vec![1, 2, 3, 4], 0).unwrap();
    assert!(matches!(
        renderer.upload_font(FontId::new(1), &bad),
        Err(RenderError::InvalidFontData(id)) if id == FontId::new(1)
    ));

    let valid_ttf = build_minimal_test_ttf();
    let bad_index = FontData::new(valid_ttf, 1).unwrap();
    assert!(matches!(
        renderer.upload_font(FontId::new(2), &bad_index),
        Err(RenderError::InvalidFontData(id)) if id == FontId::new(2)
    ));
}

#[test]
fn draw_glyph_run_renders_pixels_scales_for_hidpi_and_respects_drop() {
    let mut renderer = test_renderer();
    let font_id = FontId::new(11);
    let font = FontData::new(build_minimal_test_ttf(), 0).unwrap();
    renderer.upload_font(font_id, &font).unwrap();

    // font_size = 20, UPEM = 1000, baseline y = 24, x = 4:
    // glyph 1 覆盖逻辑区间 x in [6..22], y in [8..24], 中心在 (14, 16).
    let mut scene = Scene::new();
    scene.draw_glyph_run(
        font_id,
        20.0,
        &[PositionedGlyph {
            id: 1,
            x: 4.0,
            y: 24.0,
        }],
        green(),
    );

    let img_1x = render_offscreen(&mut renderer, 32, 32, 1.0, Color::BLACK, &scene);
    assert_eq!(img_1x.pixel(2, 2), Some(expected_rgba(Color::BLACK)));
    assert_eq!(img_1x.pixel(14, 16), Some(expected_rgba(green())));
    assert_eq!(img_1x.pixel(28, 16), Some(expected_rgba(Color::BLACK)));

    // scale_factor = 2.0: 逻辑 [6..22] x [8..24] 映射到物理 [12..44] x [16..48], 中心 (28, 32).
    let img_2x = render_offscreen(&mut renderer, 64, 64, 2.0, Color::BLACK, &scene);
    assert_eq!(img_2x.pixel(4, 4), Some(expected_rgba(Color::BLACK)));
    assert_eq!(img_2x.pixel(28, 32), Some(expected_rgba(green())));
    assert_eq!(img_2x.pixel(56, 32), Some(expected_rgba(Color::BLACK)));

    // drop_font 后重放不会崩溃且不绘制任何字形像素.
    renderer.drop_font(font_id);
    let after_drop = render_offscreen(&mut renderer, 32, 32, 1.0, Color::BLACK, &scene);
    assert_eq!(after_drop.pixel(14, 16), Some(expected_rgba(Color::BLACK)));
}

#[test]
fn draw_glyph_run_in_fragment_and_glyph_transform_render_expected_pixels() {
    let mut renderer = test_renderer();
    let font_id = FontId::new(12);
    let font = FontData::new(build_minimal_test_ttf(), 0).unwrap();
    renderer.upload_font(font_id, &font).unwrap();

    // 1. SceneFragment 包含 DrawGlyphRun 并经外层平移, 像素应与直接录制完全一致.
    let glyph = [PositionedGlyph {
        id: 1,
        x: 0.0,
        y: 20.0,
    }];
    let mut sub = Scene::new();
    sub.draw_glyph_run(font_id, 20.0, &glyph, blue());
    let fragment = sub.into_fragment();

    let mut via_fragment = Scene::new();
    via_fragment.push_transform(Affine::translate((8.0, 6.0)));
    via_fragment.include_fragment(fragment);

    let mut direct = Scene::new();
    direct.push_transform(Affine::translate((8.0, 6.0)));
    direct.draw_glyph_run(font_id, 20.0, &glyph, blue());

    let img_fragment = render_offscreen(&mut renderer, 40, 40, 1.0, Color::WHITE, &via_fragment);
    let img_direct = render_offscreen(&mut renderer, 40, 40, 1.0, Color::WHITE, &direct);
    assert_eq!(img_fragment, img_direct);
    assert_eq!(img_fragment.pixel(18, 18), Some(expected_rgba(blue())));

    // 2. glyph_transform 施加水平平移后, 字形像素位置随之偏移.
    let mut shifted = Scene::new();
    shifted.draw_glyph_run_with(
        font_id,
        20.0,
        &[PositionedGlyph {
            id: 1,
            x: 0.0,
            y: 24.0,
        }],
        red(),
        GlyphRunOptions::new()
            .with_glyph_transform(Affine::translate((12.0, 0.0)))
            .with_hint(true),
    );
    let img_shifted = render_offscreen(&mut renderer, 40, 32, 1.0, Color::BLACK, &shifted);
    // 原中心 (10, 16) 现已移到 (22, 16); 原左侧 (4, 16) 应保持背景黑.
    assert_eq!(img_shifted.pixel(4, 16), Some(expected_rgba(Color::BLACK)));
    assert_eq!(img_shifted.pixel(22, 16), Some(expected_rgba(red())));
}

#[test]
fn nested_fragment_layers_remain_isolated_across_reused_stack() {
    let mut renderer = test_renderer();

    let mut child = Scene::new();
    child.push_clip_rect(Rect::new(12.0, 12.0, 20.0, 20.0));
    child.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0), blue());
    child.pop_layer();
    let child_fragment = child.into_fragment();

    let mut scene = Scene::new();
    scene.push_clip_rect(Rect::new(8.0, 8.0, 32.0, 32.0));
    scene.include_fragment(child_fragment);
    // 子片段结束后父裁切层 [8..32] 仍必须生效, (24, 24) 染绿而 (4, 4) 保持纯黑.
    scene.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0), green());
    scene.pop_layer();

    for _ in 0..2 {
        let img = render_offscreen(&mut renderer, 40, 40, 1.0, Color::BLACK, &scene);
        assert_eq!(img.pixel(4, 4), Some(expected_rgba(Color::BLACK)));
        assert_eq!(img.pixel(24, 24), Some(expected_rgba(green())));
    }
}
