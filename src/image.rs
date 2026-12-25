//! A simple RGB image buffer and PPM encoding.

use crate::color::{Color, linear_to_srgb};

/// A simple RGB image buffer.
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Row-major pixels, each as `[r, g, b]` in the range `0..=255`.
    pub pixels: Vec<[u8; 3]>,
}

impl Image {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0, 0, 0]; (width * height) as usize],
        }
    }

    /// Store a linear color (each channel in `0.0..=1.0`) at pixel `(x, y)`.
    ///
    /// When `gamma` is true the color is sRGB-encoded for display; otherwise
    /// the linear value is written directly.
    pub fn set(&mut self, x: u32, y: u32, color: Color, gamma: bool) {
        let index = (y * self.width + x) as usize;
        self.pixels[index] = to_pixel(color, gamma);
    }

    /// Encode the image as a binary PPM (P6) file.
    pub fn to_ppm(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 3 + 32);
        out.extend_from_slice(format!("P6\n{} {}\n255\n", self.width, self.height).as_bytes());
        for pixel in &self.pixels {
            out.extend_from_slice(pixel);
        }
        out
    }
}

/// Encode a linear color as an 8-bit pixel, optionally applying sRGB gamma.
pub fn to_pixel(color: Color, gamma: bool) -> [u8; 3] {
    [
        to_byte(color[0], gamma),
        to_byte(color[1], gamma),
        to_byte(color[2], gamma),
    ]
}

fn to_byte(channel: f64, gamma: bool) -> u8 {
    let clamped = channel.clamp(0.0, 1.0);
    let encoded = if gamma { linear_to_srgb(clamped) } else { clamped };
    (encoded * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamma_encodes_midtones_brighter() {
        let mut image = Image::new(1, 1);
        image.set(0, 0, [0.5, 0.5, 0.5], true);
        assert_eq!(image.pixels[0], [188, 188, 188]);
    }

    #[test]
    fn no_gamma_writes_linear_values() {
        let mut image = Image::new(1, 1);
        image.set(0, 0, [0.5, 0.5, 0.5], false);
        assert_eq!(image.pixels[0], [128, 128, 128]);
    }

    #[test]
    fn channels_are_clamped_before_encoding() {
        let mut image = Image::new(1, 1);
        image.set(0, 0, [-0.5, 2.0, 0.0], true);
        assert_eq!(image.pixels[0], [0, 255, 0]);
    }
}
