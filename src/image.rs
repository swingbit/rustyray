//! A simple RGB image buffer and PPM encoding.

use crate::color::Color;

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
    pub fn set(&mut self, x: u32, y: u32, color: Color) {
        let index = (y * self.width + x) as usize;
        self.pixels[index] = [
            to_byte(color[0]),
            to_byte(color[1]),
            to_byte(color[2]),
        ];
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

fn to_byte(channel: f64) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}
