//! Premultiplied RGBA8 pixel buffer read back from an offscreen target.

/// Premultiplied RGBA8 pixel buffer read back from an [`OffscreenId`](crate::OffscreenId) target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl RgbaImage {
    /// Construct an RGBA8 readback image from dimensions and raw premultiplied bytes.
    ///
    /// Returns `None` if `pixels.len()` does not equal `width * height * 4`.
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if pixels.len() != expected {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Image width in physical pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Image height in physical pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Raw premultiplied RGBA8 bytes in row-major order.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Fetch the premultiplied `[r, g, b, a]` pixel at `(x, y)`, if in bounds.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        Some([
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        ])
    }
}
