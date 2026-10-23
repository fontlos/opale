//! Pixel conversion and errors shared by the CPU renderer.
//!
//! `vello_cpu` stores premultiplied RGBA8, while softbuffer expects 0RGB.
//! These helpers keep the conversion in one place so the renderer and the
//! surface code do not duplicate pixel rules.

use opale_render::RenderError;
use opale_scene::Color;
use vello_cpu::Pixmap;
use vello_cpu::color::PremulRgba8;

// 清屏颜色是 sRGB, Pixmap 存的是预乘 RGBA8.
pub(crate) fn clear_pixmap(pixmap: &mut Pixmap, color: Color) {
    let pixel = color.premultiply().to_rgba8();
    pixmap.data_mut().fill(pixel);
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
