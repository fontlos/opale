#![allow(clippy::unwrap_used)]

use opale_scene::{Color, DrawOp, Point, Scene};
use opale_text::{FontFamily, FontStyle, FontWeight, LineHeight, TextAlign, TextStyle, TextSystem};

use crate::ParleyTextSystem;

// 构造纯内存确定性 TrueType 测试字体 ("OpaleTest", 1000 UPEM):
// - glyph 0: .notdef (空轮廓, advance 500)
// - glyph 1: ' ' (0x20, 空轮廓, advance 500)
// - glyph 2..=95: ASCII 0x21..=0x7E (实心方框 [50..550, 0..700], advance 600)
// 零外部文件与 OS 系统字体依赖, 保证离线 CI 100% 确定.
fn build_ascii_test_ttf() -> Vec<u8> {
    const NUM_GLYPHS: u16 = 96; // 0 (.notdef) + 95 printable ASCII (0x20..=0x7E)

    // 1. head (54 bytes)
    let mut head = Vec::with_capacity(54);
    head.extend_from_slice(&1u16.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes());
    head.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    head.extend_from_slice(&0u32.to_be_bytes());
    head.extend_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes());
    head.extend_from_slice(&1000u16.to_be_bytes()); // unitsPerEm
    head.extend_from_slice(&0i64.to_be_bytes());
    head.extend_from_slice(&0i64.to_be_bytes());
    head.extend_from_slice(&0i16.to_be_bytes());
    head.extend_from_slice(&(-200i16).to_be_bytes());
    head.extend_from_slice(&600i16.to_be_bytes());
    head.extend_from_slice(&800i16.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes()); // macStyle: Regular
    head.extend_from_slice(&8u16.to_be_bytes());
    head.extend_from_slice(&2i16.to_be_bytes());
    head.extend_from_slice(&1i16.to_be_bytes()); // long loca offsets
    head.extend_from_slice(&0i16.to_be_bytes());

    // 2. hhea (36 bytes)
    let mut hhea = Vec::with_capacity(36);
    hhea.extend_from_slice(&1u16.to_be_bytes());
    hhea.extend_from_slice(&0u16.to_be_bytes());
    hhea.extend_from_slice(&800i16.to_be_bytes()); // ascender
    hhea.extend_from_slice(&(-200i16).to_be_bytes()); // descender
    hhea.extend_from_slice(&0i16.to_be_bytes()); // lineGap
    hhea.extend_from_slice(&600u16.to_be_bytes()); // advanceWidthMax
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&550i16.to_be_bytes());
    hhea.extend_from_slice(&1i16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&[0u8; 8]);
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&NUM_GLYPHS.to_be_bytes());

    // 3. maxp (32 bytes)
    let mut maxp = Vec::with_capacity(32);
    maxp.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    maxp.extend_from_slice(&NUM_GLYPHS.to_be_bytes());
    maxp.extend_from_slice(&4u16.to_be_bytes());
    maxp.extend_from_slice(&1u16.to_be_bytes());
    maxp.extend_from_slice(&[0u8; 22]);

    // 4. OS/2 (version 0, 78 bytes)
    let mut os2 = Vec::with_capacity(78);
    os2.extend_from_slice(&0u16.to_be_bytes()); // version 0
    os2.extend_from_slice(&600i16.to_be_bytes()); // xAvgCharWidth
    os2.extend_from_slice(&400u16.to_be_bytes()); // usWeightClass (Normal)
    os2.extend_from_slice(&5u16.to_be_bytes()); // usWidthClass (Medium)
    os2.extend_from_slice(&0u16.to_be_bytes()); // fsType
    os2.extend_from_slice(&[0u8; 20]); // subscript/superscript/strikeout
    os2.extend_from_slice(&0i16.to_be_bytes()); // sFamilyClass
    os2.extend_from_slice(&[0u8; 10]); // panose
    os2.extend_from_slice(&[0u8; 16]); // ulUnicodeRange
    os2.extend_from_slice(b"OPAL"); // achVendID
    os2.extend_from_slice(&0x0040u16.to_be_bytes()); // fsSelection: REGULAR
    os2.extend_from_slice(&0x0020u16.to_be_bytes()); // usFirstCharIndex
    os2.extend_from_slice(&0x007Eu16.to_be_bytes()); // usLastCharIndex
    os2.extend_from_slice(&800i16.to_be_bytes()); // sTypoAscender
    os2.extend_from_slice(&(-200i16).to_be_bytes()); // sTypoDescender
    os2.extend_from_slice(&0i16.to_be_bytes()); // sTypoLineGap
    os2.extend_from_slice(&800u16.to_be_bytes()); // usWinAscent
    os2.extend_from_slice(&200u16.to_be_bytes()); // usWinDescent

    // 5. hmtx + glyf + loca
    let mut square_glyph = Vec::with_capacity(36);
    square_glyph.extend_from_slice(&1i16.to_be_bytes());
    square_glyph.extend_from_slice(&50i16.to_be_bytes());
    square_glyph.extend_from_slice(&0i16.to_be_bytes());
    square_glyph.extend_from_slice(&550i16.to_be_bytes());
    square_glyph.extend_from_slice(&700i16.to_be_bytes());
    square_glyph.extend_from_slice(&3u16.to_be_bytes());
    square_glyph.extend_from_slice(&0u16.to_be_bytes());
    square_glyph.extend_from_slice(&[0x01, 0x01, 0x01, 0x01]);
    for dx in [50i16, 0, 500, 0] {
        square_glyph.extend_from_slice(&dx.to_be_bytes());
    }
    for dy in [0i16, 700, 0, -700] {
        square_glyph.extend_from_slice(&dy.to_be_bytes());
    }
    while !square_glyph.len().is_multiple_of(4) {
        square_glyph.push(0);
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
                glyf.extend_from_slice(&square_glyph);
            }
        }
    }
    loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());

    // 6. cmap (format 4, platform 3 encoding 1): 0x0020..=0x007E -> glyph 1..=95
    let mut subtable = Vec::new();
    subtable.extend_from_slice(&4u16.to_be_bytes()); // format 4
    let subtable_len_pos = subtable.len();
    subtable.extend_from_slice(&0u16.to_be_bytes()); // length placeholder
    subtable.extend_from_slice(&0u16.to_be_bytes()); // language
    subtable.extend_from_slice(&4u16.to_be_bytes()); // segCountX2 (2 segments)
    subtable.extend_from_slice(&4u16.to_be_bytes()); // searchRange
    subtable.extend_from_slice(&1u16.to_be_bytes()); // entrySelector
    subtable.extend_from_slice(&0u16.to_be_bytes()); // rangeShift
    // endCode
    subtable.extend_from_slice(&0x007Eu16.to_be_bytes());
    subtable.extend_from_slice(&0xFFFFu16.to_be_bytes());
    // reservedPad
    subtable.extend_from_slice(&0u16.to_be_bytes());
    // startCode
    subtable.extend_from_slice(&0x0020u16.to_be_bytes());
    subtable.extend_from_slice(&0xFFFFu16.to_be_bytes());
    // idDelta: (0x20 + (-0x1F)) = 1; (0xFFFF + 1) mod 65536 = 0
    subtable.extend_from_slice(&(-0x1Fi16).to_be_bytes());
    subtable.extend_from_slice(&1i16.to_be_bytes());
    // idRangeOffset
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    let sub_len = (subtable.len() as u16).to_be_bytes();
    subtable[subtable_len_pos..subtable_len_pos + 2].copy_from_slice(&sub_len);

    let mut cmap = Vec::new();
    cmap.extend_from_slice(&0u16.to_be_bytes()); // version
    cmap.extend_from_slice(&1u16.to_be_bytes()); // numTables
    cmap.extend_from_slice(&3u16.to_be_bytes()); // platformID: Windows
    cmap.extend_from_slice(&1u16.to_be_bytes()); // encodingID: Unicode BMP
    cmap.extend_from_slice(&12u32.to_be_bytes()); // offset
    cmap.extend_from_slice(&subtable);

    // 7. name (family = "OpaleTest", subfamily = "Regular")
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
    name.extend_from_slice(&0u16.to_be_bytes()); // format 0
    name.extend_from_slice(&(records.len() as u16).to_be_bytes());
    name.extend_from_slice(&string_offset.to_be_bytes());
    let mut cur_off = 0u16;
    for (name_id, bytes) in &records {
        name.extend_from_slice(&3u16.to_be_bytes()); // Windows
        name.extend_from_slice(&1u16.to_be_bytes()); // Unicode BMP
        name.extend_from_slice(&0x0409u16.to_be_bytes()); // en-US
        name.extend_from_slice(&name_id.to_be_bytes());
        name.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        name.extend_from_slice(&cur_off.to_be_bytes());
        cur_off += bytes.len() as u16;
    }
    for (_, bytes) in &records {
        name.extend_from_slice(bytes);
    }

    // 8. post (version 3.0, 32 bytes)
    let mut post = Vec::with_capacity(32);
    post.extend_from_slice(&0x0003_0000u32.to_be_bytes());
    post.extend_from_slice(&[0u8; 28]);

    // 9. SFNT 封装 (严格按 4 字节 tag 字典序)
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
    out.extend_from_slice(&128u16.to_be_bytes()); // searchRange = 16 * 8
    out.extend_from_slice(&3u16.to_be_bytes()); // entrySelector = log2(8)
    out.extend_from_slice(&32u16.to_be_bytes()); // rangeShift = 10 * 16 - 128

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

    out
}

fn test_text_system() -> ParleyTextSystem {
    let mut system = ParleyTextSystem::empty();
    let count = system.register_font_bytes(build_ascii_test_ttf());
    assert!(
        count >= 1,
        "in-memory test font should register at least one family"
    );
    system
}

fn test_style(font_size: f32) -> TextStyle {
    TextStyle::new()
        .with_family(FontFamily::named("OpaleTest"))
        .with_font_size(font_size)
        .with_line_height(LineHeight::Px(font_size * 1.25))
}

#[test]
fn single_line_measurement_scales_with_text_length_and_font_size() {
    let mut system = test_text_system();

    let empty = system.layout("", &test_style(20.0), None);
    assert_eq!(empty.width(), 0.0);
    assert!(empty.is_empty());

    // 5 个字符, 每字符 600 UPEM, 20px 字号 -> 每字符 12px, 总宽 60px.
    let small = system.layout("HELLO", &test_style(20.0), None);
    let large = system.layout("HELLO", &test_style(40.0), None);

    assert_eq!(small.line_count(), 1);
    assert!((small.width() - 60.0).abs() < 1.0, "got {}", small.width());
    assert!((large.width() - 120.0).abs() < 1.0, "got {}", large.width());
    assert!(large.height() > small.height());
}

#[test]
fn wrapping_at_max_width_breaks_into_multiple_lines_and_grows_height() {
    let mut system = test_text_system();
    let style = test_style(20.0);
    let text = "AAA BBB CCC DDD";

    let single = system.layout(text, &style, None);
    // 限制宽度为 90px (大约容纳两个 3 字符词), 必须折成多行.
    let wrapped = system.layout(text, &style, Some(90.0));

    assert_eq!(single.line_count(), 1);
    assert!(
        wrapped.line_count() >= 2,
        "expected wrapped lines >= 2, got {}",
        wrapped.line_count()
    );
    assert!(wrapped.width() <= 90.0 + 1.0);
    assert!(wrapped.height() > single.height());
}

#[test]
fn alignment_shifts_glyph_x_positions_within_bounded_width() {
    let mut system = test_text_system();
    let text = "AB"; // 24px 宽
    let max_width = Some(120.0);

    let left = system.layout(
        text,
        &test_style(20.0).with_align(TextAlign::Start),
        max_width,
    );
    let center = system.layout(
        text,
        &test_style(20.0).with_align(TextAlign::Center),
        max_width,
    );
    let right = system.layout(
        text,
        &test_style(20.0).with_align(TextAlign::End),
        max_width,
    );

    let x_left = left.runs()[0].glyphs[0].x;
    let x_center = center.runs()[0].glyphs[0].x;
    let x_right = right.runs()[0].glyphs[0].x;

    assert!(x_left < x_center, "left={x_left}, center={x_center}");
    assert!(x_center < x_right, "center={x_center}, right={x_right}");
    // 居中起点约 (120 - 24) / 2 = 48px, 右对齐起点约 120 - 24 = 96px.
    assert!((x_center - 48.0).abs() < 2.0, "center x={x_center}");
    assert!((x_right - 96.0).abs() < 2.0, "right x={x_right}");
}

#[test]
fn lazy_font_sync_queues_each_used_font_once_and_paints_scene_runs() {
    let mut system = test_text_system();
    assert!(!system.has_pending_fonts());

    let layout1 = system.layout("Hello", &test_style(20.0), None);
    assert!(system.has_pending_fonts());
    let pending = system.drain_pending_fonts();
    assert_eq!(pending.len(), 1);
    assert_eq!(system.font_count(), 1);
    assert!(!system.has_pending_fonts());

    // 再次使用同一字体排版不会重复触发上传队列, 且 FontId 保持稳定.
    let layout2 = system.layout("World", &test_style(20.0), None);
    assert!(system.drain_pending_fonts().is_empty());
    assert_eq!(layout1.runs()[0].font, pending[0].0);
    assert_eq!(layout2.runs()[0].font, pending[0].0);

    // 同一 TextLayout 可用不同颜色直接重放录制, 无需重新塑形.
    let mut scene = Scene::new();
    layout1.paint(&mut scene, Point::new(10.0, 20.0), Color::WHITE);
    layout1.paint(&mut scene, Point::new(10.0, 20.0), Color::BLACK);
    assert_eq!(scene.len(), 2);
    assert!(matches!(scene.ops()[0], DrawOp::DrawGlyphRun { .. }));
    assert!(matches!(scene.ops()[1], DrawOp::DrawGlyphRun { .. }));
}

#[test]
fn caret_hit_test_and_range_rects_support_text_input_queries() {
    let mut system = test_text_system();
    let style = test_style(20.0);

    // 空文本光标应返回非零高度的合法矩形.
    let empty = system.layout("", &style, None);
    let empty_caret = empty.caret_rect(0, 2.0);
    assert_eq!(empty_caret.x0, 0.0);
    assert!(empty_caret.width() >= 2.0);
    assert!(empty_caret.height() >= 20.0);
    assert_eq!(empty.hit_test(Point::new(15.0, 10.0)), 0);

    // 非空文本 "ABCD" (每字符 12px): 光标 X 单调递增, 且 hit_test 与 caret_rect 互逆.
    let layout = system.layout("ABCD", &style, None);
    let c0 = layout.caret_rect(0, 2.0);
    let c2 = layout.caret_rect(2, 2.0);
    let c4 = layout.caret_rect(4, 2.0);
    let c_overflow = layout.caret_rect(999, 2.0);

    assert!(c0.x0 < c2.x0 && c2.x0 < c4.x0);
    assert_eq!(c4, c_overflow);

    let mid_y = (c0.y0 + c0.y1) * 0.5;
    assert_eq!(layout.hit_test(Point::new(0.5, mid_y)), 0);
    assert_eq!(layout.hit_test(Point::new(c2.x0 + 1.0, mid_y)), 2);
    assert_eq!(layout.hit_test(Point::new(200.0, mid_y)), 4);

    // 选区/preedit 范围矩形覆盖非零宽度.
    let rects = layout.range_rects(1..3);
    assert_eq!(rects.len(), 1);
    assert!((rects[0].width() - 24.0).abs() < 2.0, "got {:?}", rects[0]);
    let inverted = std::ops::Range { start: 3, end: 1 };
    assert!(layout.range_rects(inverted).is_empty());
}

#[test]
fn text_style_sanitizes_invalid_values_and_supports_synthetic_italic() {
    let mut system = test_text_system();
    let style = TextStyle::new()
        .with_family(FontFamily::named("OpaleTest"))
        .with_font_size(f32::NAN)
        .with_weight(FontWeight::new(f32::INFINITY))
        .with_style(FontStyle::Italic)
        .with_letter_spacing(2.0);

    assert_eq!(style.font_size, 14.0);
    assert_eq!(style.weight, FontWeight::NORMAL);

    let layout = system.layout("HI", &style, None);
    assert!(!layout.is_empty());
    // 单一 Regular 字体面请求 Italic 时, parley 应生成合成斜体 skew 变换.
    assert!(layout.runs()[0].glyph_transform.is_some());
}

#[cfg(feature = "system-fonts")]
#[test]
fn system_fonts_shape_latin_and_cjk_without_panicking() {
    let mut system = ParleyTextSystem::new();
    let style = TextStyle::new()
        .with_family(FontFamily::SystemUi)
        .with_font_size(16.0);
    let layout = system.layout("Opale 文本引擎 123", &style, Some(240.0));

    assert!(layout.width() > 0.0);
    assert!(layout.height() > 0.0);
    assert!(!layout.runs().is_empty());
    assert!(!system.drain_pending_fonts().is_empty());
}

#[test]
fn font_bytes_are_zero_copy_shared_and_registered_snapshot_survives_drain() {
    use std::sync::Arc;

    let mut system = ParleyTextSystem::empty();
    let raw: Arc<[u8]> = Arc::from(build_ascii_test_ttf());
    let registered = system.register_font_bytes(Arc::clone(&raw));
    assert!(registered >= 1);

    let layout = system.layout("ABC", &test_style(16.0), None);
    assert!(format!("{system:?}").contains("ParleyTextSystem"));
    assert!(format!("{layout:?}").contains("TextLayout"));

    let pending = system.drain_pending_fonts();
    assert_eq!(pending.len(), 1);
    assert!(std::ptr::eq(pending[0].1.as_slice().as_ptr(), raw.as_ptr()));
    assert!(!system.has_pending_fonts());

    // drain 之后仍可通过 registered_fonts() 重建/重传字体表.
    let all = system.registered_fonts();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].0, pending[0].0);
    assert!(std::ptr::eq(all[0].1.as_slice().as_ptr(), raw.as_ptr()));
}

#[test]
fn non_finite_public_letter_spacing_is_ignored_during_layout() {
    let mut system = test_text_system();
    let mut style = test_style(20.0);
    style.letter_spacing = f32::NAN;

    let layout = system.layout("ABC", &style, None);
    assert!(layout.width().is_finite() && layout.width() > 0.0);
    assert!(layout.height().is_finite() && layout.height() > 0.0);
}

#[test]
fn multiline_affinity_vertical_navigation_and_selection_rects_work() {
    use opale_text::{Affinity, TextPosition};

    let mut system = test_text_system();
    let style = test_style(20.0);
    // "AAAA BBBB\nCCCC": 限制宽度 70px -> 第 0 行软折行 "AAAA ", 第 1 行硬换行 "BBBB\n", 第 2 行 "CCCC".
    let text = "AAAA BBBB\nCCCC";
    let layout = system.layout(text, &style, Some(70.0));
    assert_eq!(layout.line_count(), 3);

    // 软换行行尾应返回 Affinity::Upstream, 光标仍留在第 0 行而非跳到第 1 行.
    let line0_end = layout.line_end(text, TextPosition::downstream(0));
    assert_eq!(line0_end.affinity, Affinity::Upstream);
    assert_eq!(layout.line_index_for(line0_end), 0);

    // 硬换行行尾停在 '\n' 之前.
    let line1_start = layout.line_start(TextPosition::downstream(6));
    assert_eq!(layout.line_index_for(line1_start), 1);
    let line1_end = layout.line_end(text, line1_start);
    assert_eq!(&text[line1_end.index..line1_end.index + 1], "\n");

    // 垂直导航保持 preferred_x 跨行跳转.
    let pos_top = TextPosition::downstream(2);
    let pref_x = layout.caret_rect_at(pos_top, 1.5).x0;
    let pos_mid = layout.move_vertical(pos_top, 1, pref_x);
    assert_eq!(layout.line_index_for(pos_mid), 1);
    let pos_bot = layout.move_vertical(pos_mid, 1, pref_x);
    assert_eq!(layout.line_index_for(pos_bot), 2);
    let pos_back = layout.move_vertical(pos_bot, -2, pref_x);
    assert_eq!(layout.line_index_for(pos_back), 0);

    // 跨多行选区返回每行一个矩形.
    let rects = layout.selection_rects(
        TextPosition::downstream(1),
        TextPosition::downstream(text.len() - 1),
    );
    assert_eq!(rects.len(), 3);
}
