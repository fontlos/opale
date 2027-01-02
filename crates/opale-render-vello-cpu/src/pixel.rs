//! Pixel conversion and errors shared by the CPU renderer.
//!
//! `vello_cpu` stores premultiplied RGBA8, while softbuffer expects 0RGB.
//! These helpers keep the conversion in one place so the renderer and the
//! surface code do not duplicate pixel rules.

use opale_render::RenderError;
use opale_scene::{BezPath, Color, Rect};
use vello_cpu::Pixmap;
use vello_cpu::color::PremulRgba8;

/// Clamped non-empty integer physical pixel rectangle `[x0, x1) x [y0, y1)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PhysRect {
    pub(crate) x0: u16,
    pub(crate) y0: u16,
    pub(crate) x1: u16,
    pub(crate) y1: u16,
}

impl PhysRect {
    pub(crate) fn to_rect(self) -> Rect {
        Rect::new(
            f64::from(self.x0),
            f64::from(self.y0),
            f64::from(self.x1),
            f64::from(self.y1),
        )
    }

    pub(crate) fn overlaps_or_touches(self, other: Self) -> bool {
        self.x0 <= other.x1 && other.x0 <= self.x1 && self.y0 <= other.y1 && other.y0 <= self.y1
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }
}

/// Convert logical damage rectangles into coalesced, clamped physical pixel rectangles
/// using outward integer rounding (`floor` min, `ceil` max) so sub-pixel AA is never clipped.
pub(crate) fn logical_damage_to_physical(
    damage: &[Rect],
    scale: f64,
    width: u16,
    height: u16,
) -> Vec<PhysRect> {
    if damage.is_empty() || width == 0 || height == 0 {
        return Vec::new();
    }
    let max_x = f64::from(width);
    let max_y = f64::from(height);
    let mut out: Vec<PhysRect> = Vec::with_capacity(damage.len());

    for rect in damage {
        if !rect.x0.is_finite()
            || !rect.y0.is_finite()
            || !rect.x1.is_finite()
            || !rect.y1.is_finite()
        {
            continue;
        }
        let x0 = (rect.x0 * scale).floor().clamp(0.0, max_x) as u16;
        let y0 = (rect.y0 * scale).floor().clamp(0.0, max_y) as u16;
        let x1 = (rect.x1 * scale).ceil().clamp(0.0, max_x) as u16;
        let y1 = (rect.y1 * scale).ceil().clamp(0.0, max_y) as u16;
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        push_coalesced_phys_rect(&mut out, PhysRect { x0, y0, x1, y1 });
    }
    out
}

pub(crate) fn push_coalesced_phys_rect(list: &mut Vec<PhysRect>, mut rect: PhysRect) {
    loop {
        let mut absorbed = false;
        let mut idx = 0;
        while idx < list.len() {
            if list[idx].overlaps_or_touches(rect) {
                rect = rect.union(list.swap_remove(idx));
                absorbed = true;
            } else {
                idx += 1;
            }
        }
        if !absorbed {
            break;
        }
    }
    list.push(rect);
}

/// Build a single clockwise multi-rect `BezPath` in physical pixel coordinates for clipping.
pub(crate) fn build_damage_clip_path(rects: &[PhysRect]) -> (BezPath, Rect) {
    let mut path = BezPath::new();
    let mut bounds = rects[0].to_rect();
    for r in rects {
        let rect = r.to_rect();
        bounds = bounds.union(rect);
        path.move_to((rect.x0, rect.y0));
        path.line_to((rect.x1, rect.y0));
        path.line_to((rect.x1, rect.y1));
        path.line_to((rect.x0, rect.y1));
        path.close_path();
    }
    (path, bounds)
}

// 清屏颜色是 sRGB, Pixmap 存的是预乘 RGBA8.
pub(crate) fn clear_pixmap(pixmap: &mut Pixmap, color: Color) {
    let pixel = color.premultiply().to_rgba8();
    pixmap.data_mut().fill(pixel);
}

// 仅清除物理脏矩形覆盖的像素行切片, 保持未受损像素原样留存.
pub(crate) fn clear_pixmap_rects(pixmap: &mut Pixmap, rects: &[PhysRect], color: Color) {
    let pixel = color.premultiply().to_rgba8();
    let stride = usize::from(pixmap.width());
    let data = pixmap.data_mut();
    for r in rects {
        let x0 = usize::from(r.x0);
        let x1 = usize::from(r.x1);
        for y in usize::from(r.y0)..usize::from(r.y1) {
            let row_start = y * stride;
            data[row_start + x0..row_start + x1].fill(pixel);
        }
    }
}

// softbuffer 的错误带原始窗口指针, 不满足 RenderError 的 Send + Sync 要求;
// 转成字符串保留信息, 同时让错误能跨线程传递.
pub(crate) fn softbuffer_error(error: softbuffer::SoftBufferError) -> RenderError {
    RenderError::backend(std::io::Error::other(format!("softbuffer: {error}")))
}

// softbuffer 要 0RGB, 最高 8 位必须为 0; alpha 直接丢弃.
pub(crate) fn pack_pixel(pixel: PremulRgba8) -> u32 {
    (u32::from(pixel.r) << 16) | (u32::from(pixel.g) << 8) | u32::from(pixel.b)
}

// 把直通 sRGB RGBA8 图像数据转换为 vello_cpu 所需的预乘 Pixmap.
pub(crate) fn premul_pixmap_from_rgba8(width: u16, height: u16, rgba: &[u8]) -> Pixmap {
    let mut pixmap = Pixmap::new(width, height);
    for (dst, chunk) in pixmap.data_mut().iter_mut().zip(rgba.as_chunks::<4>().0) {
        let a = u16::from(chunk[3]);
        let r = ((u16::from(chunk[0]) * a + 127) / 255) as u8;
        let g = ((u16::from(chunk[1]) * a + 127) / 255) as u8;
        let b = ((u16::from(chunk[2]) * a + 127) / 255) as u8;
        *dst = PremulRgba8 {
            r,
            g,
            b,
            a: chunk[3],
        };
    }
    pixmap
}
