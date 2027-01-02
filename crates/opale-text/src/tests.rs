use std::ops::Range;
use std::sync::Arc;

use opale_scene::resource::{FontId, PositionedGlyph};
use opale_scene::{Color, DrawOp, Point, Rect, Scene, Size};

use crate::{
    FontFamily, FontStyle, FontWeight, LineHeight, LineMetrics, NoopTextSystem, ShapedRun,
    TextAlign, TextHitTest, TextLayout, TextStyle, TextSystem,
};

#[derive(Debug)]
struct StubHitTest {
    caret_height: f64,
}

impl TextHitTest for StubHitTest {
    fn hit_test(&self, point: Point) -> usize {
        if point.x >= 10.0 { 4 } else { 0 }
    }

    fn caret_rect(&self, byte_index: usize, caret_width: f64) -> Rect {
        let x = (byte_index as f64) * 5.0;
        Rect::new(x, 0.0, x + caret_width, self.caret_height)
    }

    fn range_rects(&self, range: Range<usize>) -> Vec<Rect> {
        vec![Rect::new(
            (range.start as f64) * 5.0,
            0.0,
            (range.end as f64) * 5.0,
            16.0,
        )]
    }
}

#[test]
fn text_style_sanitizes_invalid_numeric_inputs() {
    let style = TextStyle::new()
        .with_family(FontFamily::named("Inter"))
        .with_font_size(f32::NAN)
        .with_weight(FontWeight::new(f32::INFINITY))
        .with_style(FontStyle::Italic)
        .with_align(TextAlign::Center)
        .with_line_height(LineHeight::Multiple(f32::NAN))
        .with_letter_spacing(f32::INFINITY);

    assert_eq!(style.font_size, 14.0);
    assert_eq!(style.sanitized_font_size(), 14.0);
    assert_eq!(style.weight, FontWeight::NORMAL);
    assert_eq!(style.letter_spacing, 0.0);
    assert_eq!(style.line_height.sanitized(), LineHeight::Multiple(1.25));
    assert!((style.line_height.resolve_fallback(20.0) - 25.0).abs() < 1e-4);
}

#[test]
fn noop_text_system_and_box_forwarding_produce_empty_layouts() {
    let mut boxed: Box<dyn TextSystem> = Box::new(NoopTextSystem::new());
    assert_eq!(boxed.register_font_bytes(Arc::from([1u8, 2, 3])), 0);
    assert!(!boxed.has_pending_fonts());
    assert_eq!(boxed.font_count(), 0);
    assert!(boxed.registered_fonts().is_empty());
    assert!(boxed.drain_pending_fonts().is_empty());

    let style = TextStyle::new()
        .with_font_size(20.0)
        .with_line_height(LineHeight::Px(28.0));
    let layout = boxed.layout("Hello", &style, Some(100.0));
    assert!(layout.is_empty());
    assert_eq!(layout.size(), Size::ZERO);
    assert_eq!(layout.fallback_line_height(), 28.0);
    assert_eq!(layout.caret_rect(0, 2.0), Rect::new(0.0, 0.0, 2.0, 28.0));
}

#[test]
fn text_layout_paints_runs_and_enforces_hit_test_bounds_and_fallback_height() {
    let runs = vec![ShapedRun {
        font: FontId::new(1),
        font_size: 16.0,
        glyphs: vec![PositionedGlyph {
            id: 42,
            x: 0.0,
            y: 12.0,
        }],
        normalized_coords: Vec::new(),
        glyph_transform: None,
    }];
    let lines = vec![LineMetrics {
        baseline: 12.0,
        min_coord: 0.0,
        max_coord: 16.0,
        advance: 20.0,
        text_range: 0..4,
    }];
    let layout = TextLayout::new(
        4,
        runs,
        lines,
        Size::new(20.0, 16.0),
        18.0,
        Some(Arc::new(StubHitTest { caret_height: 0.0 })),
    );

    assert_eq!(layout.line_count(), 1);
    assert_eq!(layout.lines()[0].height(), 16.0);
    assert_eq!(layout.hit_test(Point::new(12.0, 4.0)), 4);
    // 后端返回 0 高度光标时, TextLayout 应自动兜底 fallback_line_height.
    let caret = layout.caret_rect(99, 2.0);
    assert_eq!(caret, Rect::new(20.0, 0.0, 22.0, 18.0));

    let rects = layout.range_rects(1..10);
    assert_eq!(rects, vec![Rect::new(5.0, 0.0, 20.0, 16.0)]);
    let inverted = Range { start: 3, end: 1 };
    assert!(layout.range_rects(inverted).is_empty());

    let mut scene = Scene::new();
    layout.paint(&mut scene, Point::new(4.0, 8.0), Color::WHITE);
    assert_eq!(scene.len(), 1);
    assert!(matches!(scene.ops()[0], DrawOp::DrawGlyphRun { .. }));
}
