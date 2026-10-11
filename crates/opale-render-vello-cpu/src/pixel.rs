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
