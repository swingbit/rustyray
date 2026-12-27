//! Linear RGB colors and component-wise color arithmetic.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer};

/// A linear RGB color, each channel in `0.0..=1.0`.
pub type Color = [f64; 3];

/// Add two colors component-wise.
pub fn color_add(a: Color, b: Color) -> Color {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Multiply two colors component-wise (for example, albedo by light color).
pub fn color_mul(a: Color, b: Color) -> Color {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

/// Scale every channel of a color by `s`.
pub fn color_scale(a: Color, s: f64) -> Color {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// Linearly interpolate from `a` to `b` by `t` (`0.0` gives `a`, `1.0` gives `b`).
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

/// Convert an sRGB color (each channel in `0..=1`) to linear.
pub fn srgb(r: f64, g: f64, b: f64) -> Color {
    [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b)]
}

/// Convert an sRGB color to linear.
pub fn color_to_linear(color: Color) -> Color {
    srgb(color[0], color[1], color[2])
}

/// Named colors as linear RGB values corresponding to the sRGB colors of the
/// same name. Pure primaries are identical in both spaces; midtones such as
/// [`GRAY`] and [`ORANGE`] are converted from their sRGB values.
/// Linear black.
pub const BLACK: Color = [0.0, 0.0, 0.0];
/// Linear white.
pub const WHITE: Color = [1.0, 1.0, 1.0];
/// Linear red.
pub const RED: Color = [1.0, 0.0, 0.0];
/// Linear green.
pub const GREEN: Color = [0.0, 1.0, 0.0];
/// Linear blue.
pub const BLUE: Color = [0.0, 0.0, 1.0];
/// Linear yellow.
pub const YELLOW: Color = [1.0, 1.0, 0.0];
/// Linear cyan.
pub const CYAN: Color = [0.0, 1.0, 1.0];
/// Linear magenta.
pub const MAGENTA: Color = [1.0, 0.0, 1.0];
/// sRGB `(0.5, 0.5, 0.5)` converted to linear.
pub const GRAY: Color = [0.214041, 0.214041, 0.214041];
/// sRGB `(1.0, 0.5, 0.0)` converted to linear.
pub const ORANGE: Color = [1.0, 0.214041, 0.0];

/// Names accepted for colors in scene files.
pub const NAMED_COLORS: &[&str] = &[
    "black", "white", "red", "green", "blue", "yellow", "cyan", "magenta", "gray", "grey",
    "orange",
];

/// Look up an sRGB color by name (case-insensitive).
pub fn named_srgb(name: &str) -> Option<[f64; 3]> {
    match name.to_ascii_lowercase().as_str() {
        "black" => Some([0.0, 0.0, 0.0]),
        "white" => Some([1.0, 1.0, 1.0]),
        "red" => Some([1.0, 0.0, 0.0]),
        "green" => Some([0.0, 1.0, 0.0]),
        "blue" => Some([0.0, 0.0, 1.0]),
        "yellow" => Some([1.0, 1.0, 0.0]),
        "cyan" => Some([0.0, 1.0, 1.0]),
        "magenta" => Some([1.0, 0.0, 1.0]),
        "gray" | "grey" => Some([0.5, 0.5, 0.5]),
        "orange" => Some([1.0, 0.5, 0.0]),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ColorRepr {
    Name(String),
    Rgb([f64; 3]),
}

/// Deserialize a color from either an sRGB triple or a named color.
pub fn deserialize_color<'de, D>(deserializer: D) -> Result<Color, D::Error>
where
    D: Deserializer<'de>,
{
    match ColorRepr::deserialize(deserializer)? {
        ColorRepr::Rgb(rgb) => Ok(rgb),
        ColorRepr::Name(name) => named_srgb(&name)
            .ok_or_else(|| D::Error::unknown_variant(&name, NAMED_COLORS)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_round_trips_linear_values() {
        for c in [0.0, 0.01, 0.1, 0.5, 0.9, 1.0] {
            let encoded = linear_to_srgb(c);
            let decoded = srgb_to_linear(encoded);
            assert!((decoded - c).abs() < 1e-9, "round trip failed for {c}");
        }
    }

    #[test]
    fn srgb_midpoint_is_brighter_than_linear() {
        // Linear 0.5 encodes to about 0.735 in sRGB.
        assert!((linear_to_srgb(0.5) - 0.7353569).abs() < 1e-6);
        // sRGB 0.5 decodes to about 0.214 in linear.
        assert!((srgb_to_linear(0.5) - 0.2140411).abs() < 1e-6);
    }

    #[test]
    fn srgb_curve_is_continuous_at_the_threshold() {
        let linear = 0.0031308;
        let encoded = linear_to_srgb(linear);
        assert!((encoded - 0.04045).abs() < 1e-5);
        assert!((srgb_to_linear(encoded) - linear).abs() < 1e-9);
    }

    #[test]
    fn color_to_linear_converts_each_channel() {
        let linear = color_to_linear([0.5, 0.5, 0.5]);
        assert!((linear[0] - srgb_to_linear(0.5)).abs() < 1e-9);
        assert!((linear[1] - srgb_to_linear(0.5)).abs() < 1e-9);
        assert!((linear[2] - srgb_to_linear(0.5)).abs() < 1e-9);
    }

    #[test]
    fn named_colors_match_their_srgb_values() {
        assert_eq!(RED, [1.0, 0.0, 0.0]);
        assert_eq!(BLUE, [0.0, 0.0, 1.0]);
        assert_eq!(YELLOW, [1.0, 1.0, 0.0]);
        assert!((GRAY[0] - srgb_to_linear(0.5)).abs() < 1e-6);
        assert!((ORANGE[1] - srgb_to_linear(0.5)).abs() < 1e-6);
    }

    #[derive(Deserialize)]
    struct ColorWrapper {
        #[serde(deserialize_with = "deserialize_color")]
        color: Color,
    }

    #[test]
    fn deserializes_named_and_numeric_colors() {
        let named: ColorWrapper = serde_yaml_ng::from_str(r#"{"color": "red"}"#).unwrap();
        assert_eq!(named.color, [1.0, 0.0, 0.0]);

        let numeric: ColorWrapper =
            serde_yaml_ng::from_str(r#"{"color": [0.1, 0.2, 0.3]}"#).unwrap();
        assert_eq!(numeric.color, [0.1, 0.2, 0.3]);

        let gray: ColorWrapper = serde_yaml_ng::from_str(r#"{"color": "gray"}"#).unwrap();
        assert_eq!(gray.color, [0.5, 0.5, 0.5]);
    }

    #[test]
    fn rejects_unknown_color_names() {
        let result: Result<ColorWrapper, _> = serde_yaml_ng::from_str(r#"{"color": "chartreuse"}"#);
        assert!(result.is_err());
    }
}
