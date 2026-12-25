//! Linear RGB colors and component-wise color arithmetic.

/// A linear RGB color, each channel in `0.0..=1.0`.
pub type Color = [f64; 3];

pub fn color_add(a: Color, b: Color) -> Color {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn color_mul(a: Color, b: Color) -> Color {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

pub fn color_scale(a: Color, s: f64) -> Color {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub fn color_blend(a: Color, b: Color, t: f64) -> Color {
    [
        a[0] * (1.0 - t) + b[0] * t,
        a[1] * (1.0 - t) + b[1] * t,
        a[2] * (1.0 - t) + b[2] * t,
    ]
}

/// Encode a linear channel (0..=1) for an sRGB display.
pub fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Decode an sRGB channel (0..=1) back to linear light.
pub fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
