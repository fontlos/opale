use std::sync::Arc;

use super::color::{hex, rgb, rgba};
use super::resource::{FontData, FontId, GlyphRunOptions, ImageData, PositionedGlyph};
use super::*;

fn unit_rect() -> Rect {
    Rect::new(0.0, 0.0, 10.0, 10.0)
}

#[test]
fn scene_and_fragment_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}

    assert_send_sync::<Scene>();
    assert_send_sync::<SceneFragment>();
    assert_send_sync::<DrawOp>();
    assert_send_sync::<ImageData>();
    assert_send_sync::<FontData>();
}

#[test]
fn records_rounded_rects_and_box_shadows_without_path_allocation() {
    let mut scene = Scene::new();
    let rrect = RoundedRect::new(0.0, 0.0, 100.0, 40.0, 12.0);
    let shadow = BoxShadow::new(Vec2::new(0.0, 4.0), 12.0, Color::BLACK).with_spread(2.0);

    scene.box_shadow(rrect, shadow);
    scene.fill_rounded_rect(rrect, Color::WHITE);
    scene.stroke_rounded_rect(rrect, 2.0, Color::BLACK);

    assert_eq!(scene.len(), 3);
    assert!(matches!(
        scene.ops(),
        [
            DrawOp::BoxShadow { .. },
            DrawOp::FillRoundedRect { .. },
            DrawOp::StrokeRoundedRect { .. }
        ]
    ));
}

#[test]
fn paths_and_glyph_runs_resolve_from_side_pools() {
    let mut scene = Scene::new();
    let mut path = BezPath::new();
    path.move_to((0.0, 0.0));
    path.line_to((10.0, 10.0));
    path.close_path();

    scene.fill_path(path.clone(), Color::BLACK);
    scene.stroke_path(path.clone(), Stroke::new(1.5), Color::BLACK);

    let glyphs = [
        PositionedGlyph {
            id: 10,
            x: 0.0,
            y: 12.0,
        },
        PositionedGlyph {
            id: 11,
            x: 8.5,
            y: 12.0,
        },
    ];
    scene.draw_glyph_run(FontId::new(1), 14.0, &glyphs, Color::WHITE);

    assert_eq!(scene.len(), 3);
    match &scene.ops()[0] {
        DrawOp::FillPath { path: id, .. } => assert_eq!(scene.path(*id), Some(&path)),
        other => panic!("unexpected op: {other:?}"),
    }
    match &scene.ops()[2] {
        DrawOp::DrawGlyphRun {
            font,
            glyphs: range,
            normalized_coords,
            glyph_transform,
            hint,
            ..
        } => {
            assert_eq!(*font, FontId::new(1));
            assert_eq!(scene.glyphs(range.clone()), Some(glyphs.as_slice()));
            assert_eq!(
                scene.normalized_coords(normalized_coords.clone()),
                Some(&[][..])
            );
            assert_eq!(*glyph_transform, None);
            assert!(!*hint);
        }
        other => panic!("unexpected op: {other:?}"),
    }
}

#[test]
fn glyph_run_options_and_variation_coords_roundtrip_through_fragment() {
    let glyphs = [PositionedGlyph {
        id: 42,
        x: 1.5,
        y: 10.0,
    }];
    let coords = [4096_i16, -2048_i16];
    let skew = Affine::skew(0.25, 0.0);

    let mut scene = Scene::new();
    scene.draw_glyph_run_with(
        FontId::new(9),
        18.0,
        &glyphs,
        Color::BLACK,
        GlyphRunOptions::new()
            .with_normalized_coords(&coords)
            .with_glyph_transform(skew)
            .with_hint(true),
    );

    let fragment = scene.into_fragment();
    match &fragment.ops()[0] {
        DrawOp::DrawGlyphRun {
            font,
            font_size,
            glyphs: glyph_range,
            normalized_coords,
            glyph_transform,
            hint,
            ..
        } => {
            assert_eq!(*font, FontId::new(9));
            assert_eq!(*font_size, 18.0);
            assert_eq!(
                fragment.glyphs(glyph_range.clone()),
                Some(glyphs.as_slice())
            );
            assert_eq!(
                fragment.normalized_coords(normalized_coords.clone()),
                Some(coords.as_slice())
            );
            assert_eq!(*glyph_transform, Some(skew));
            assert!(*hint);
        }
        other => panic!("unexpected op: {other:?}"),
    }
}

#[test]
fn font_data_validates_non_empty_bytes_and_collection_index() {
    assert!(FontData::new(Vec::<u8>::new(), 0).is_none());

    let bytes = vec![0x00, 0x01, 0x00, 0x00];
    let font = FontData::new(bytes.clone(), 2).expect("non-empty font bytes should succeed");
    assert_eq!(font.as_slice(), bytes.as_slice());
    assert_eq!(font.shared_bytes().as_ref().as_ref(), bytes.as_slice());
    assert_eq!(font.index(), 2);
}

#[test]
fn layers_and_transforms_compose_and_pair_cleanly() {
    let mut scene = Scene::new();
    let translate = Affine::translate((10.0, 20.0));
    let scale = Affine::scale(2.0);

    scene.push_transform(translate);
    scene.push_layer(Layer::clip_rect(unit_rect()).with_opacity(0.5));
    scene.push_transform(scale);
    scene.fill_rect(unit_rect(), Color::BLACK);
    assert!(scene.pop_transform());
    assert_eq!(scene.layer_depth(), 1);
    assert!(scene.pop_layer());
    assert!(!scene.pop_layer());
    assert!(scene.pop_transform());
    assert!(!scene.pop_transform());

    assert!(matches!(
        scene.ops(),
        [
            DrawOp::PushLayer {
                layer: Layer {
                    clip: ClipShape::Rect(_),
                    ..
                },
                transform,
            },
            DrawOp::FillRect { .. },
            DrawOp::PopLayer
        ] if *transform == translate
    ));
    match &scene.ops()[1] {
        DrawOp::FillRect { transform, .. } => assert_eq!(*transform, translate * scale),
        other => panic!("unexpected op: {other:?}"),
    }
}

#[test]
fn fragments_can_be_included_and_reused_across_scenes() {
    let mut sub = Scene::new();
    sub.fill_rect(unit_rect(), Color::BLACK);
    let fragment = sub.into_fragment();
    assert_eq!(fragment.len(), 1);

    let mut root = Scene::new();
    root.push_transform(Affine::translate((50.0, 60.0)));
    root.include_fragment(Arc::clone(&fragment));

    assert_eq!(root.len(), 1);
    assert!(matches!(
        &root.ops()[0],
        DrawOp::IncludeFragment {
            fragment: included,
            transform,
        } if Arc::ptr_eq(included, &fragment) && *transform == Affine::translate((50.0, 60.0))
    ));
}

#[test]
fn revision_advances_on_mutation_and_clear_while_eq_ignores_revision() {
    let mut a = Scene::new();
    assert_eq!(a.revision(), 0);
    a.fill_rect(unit_rect(), Color::BLACK);
    assert_eq!(a.revision(), 1);
    a.push_transform(Affine::scale(2.0));
    assert_eq!(a.revision(), 1);

    let mut b = Scene::new();
    b.clear();
    b.fill_rect(unit_rect(), Color::BLACK);
    b.push_transform(Affine::scale(2.0));

    assert_eq!(a, b);
    assert_ne!(a.revision(), b.revision());

    a.clear();
    assert!(a.is_empty());
    assert_eq!(a.layer_depth(), 0);
    assert_eq!(a.transform(), Affine::IDENTITY);
}

#[test]
fn image_data_validates_pixel_buffer_dimensions() {
    assert!(ImageData::new(0, 4, vec![]).is_none());
    assert!(ImageData::new(2, 2, vec![0; 15]).is_none());
    let valid = ImageData::new(2, 2, vec![255; 16]).expect("2x2 RGBA8 needs 16 bytes");
    assert_eq!(valid.width(), 2);
    assert_eq!(valid.height(), 2);
    assert_eq!(valid.pixels().len(), 16);
}

#[test]
fn color_helpers_and_box_shadow_drop_preserve_expected_values() {
    assert_eq!(rgb(137, 180, 250), Color::from_rgb8(137, 180, 250));
    assert_eq!(hex(0x89b4fa), Color::from_rgb8(137, 180, 250));

    let half = rgba(137, 180, 250, 0.375);
    assert_eq!(half.components[3], 0.375);
    assert_eq!(rgba(0, 0, 0, -2.0).components[3], 0.0);
    assert_eq!(rgba(0, 0, 0, 2.0).components[3], 1.0);
    assert_eq!(rgba(0, 0, 0, f32::NAN).components[3], 0.0);

    assert_eq!(
        BoxShadow::drop(0.0, 12.0, 24.0, half),
        BoxShadow::new(Vec2::new(0.0, 12.0), 24.0, half)
    );
}
