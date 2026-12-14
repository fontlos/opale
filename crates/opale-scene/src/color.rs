//! Concise CSS-style color constructors built on [`peniko::Color`].

pub use peniko::Color;

/// Create an opaque sRGB [`Color`] from 8-bit red, green, and blue channels.
pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}

/// Create an sRGB [`Color`] from 8-bit RGB channels and a floating-point alpha in `0.0..=1.0`.
///
/// Alpha is clamped to `0.0..=1.0` (with non-finite values mapped to `0.0`)
/// and preserved at full `f32` precision inside [`Color`].
pub fn rgba(r: u8, g: u8, b: u8, alpha: f32) -> Color {
    let a = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };
    Color::from_rgb8(r, g, b).with_alpha(a)
}

/// Create an opaque sRGB [`Color`] from a 24-bit `0xRRGGBB` hexadecimal value.
///
/// Combine with [`Color::with_alpha`] for translucent hex colors, e.g.
/// `hex(0x89b4fa).with_alpha(0.3)`.
pub const fn hex(value: u32) -> Color {
    let r = ((value >> 16) & 0xFF) as u8;
    let g = ((value >> 8) & 0xFF) as u8;
    let b = (value & 0xFF) as u8;
    Color::from_rgb8(r, g, b)
}
