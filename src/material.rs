//! Surface materials and their presets.

use serde::Deserialize;

use crate::color::{color_to_linear, Color};

pub(crate) fn default_color() -> Color {
    [1.0, 1.0, 1.0]
}

fn default_black() -> Color {
    [0.0, 0.0, 0.0]
}

fn default_shininess() -> f64 {
    1.0
}

fn default_refractive_index() -> f64 {
    1.0
}

fn default_scale() -> f64 {
    1.0
}

/// A procedural surface pattern that varies the albedo across a surface.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Pattern {
    /// Alternating two-color checkerboard.
    Checker(Checker),
}

impl Pattern {
    /// Convert all sRGB-authored colors in the pattern to linear.
    pub fn linearize_colors(&mut self) {
        match self {
            Pattern::Checker(checker) => {
                checker.color_a = color_to_linear(checker.color_a);
                checker.color_b = color_to_linear(checker.color_b);
            }
        }
    }
}

/// Alternating two-color checkerboard in surface UV space.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Checker {
    /// Color of cells where the checker parity is even (default white).
    #[serde(default = "default_color")]
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub color_a: Color,
    /// Color of cells where the checker parity is odd (default black).
    #[serde(default = "default_black")]
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub color_b: Color,
    /// Size of one checker cell in UV units (world units for most shapes).
    #[serde(default = "default_scale")]
    pub scale: f64,
}

impl Checker {
    /// The checker color at surface coordinates `(u, v)`.
    pub fn color_at(&self, u: f64, v: f64) -> Color {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let cell_u = (u / scale).floor() as i64;
        let cell_v = (v / scale).floor() as i64;
        if (cell_u + cell_v).rem_euclid(2) == 0 {
            self.color_a
        } else {
            self.color_b
        }
    }
}

/// How a surface responds to light.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Material {
    /// Base surface color (default white). Overridden by `pattern` when set.
    #[serde(default = "default_color")]
    #[serde(alias = "color")]
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub albedo: Color,
    /// Specular highlight color (default black, meaning no highlight).
    #[serde(default)]
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub specular: Color,
    /// Blinn-Phong specular exponent; higher values give tighter highlights.
    #[serde(default = "default_shininess")]
    pub shininess: f64,
    /// Fraction of light reflected as a mirror, in `0.0..=1.0` (default `0.0`).
    #[serde(default)]
    pub reflectivity: f64,
    /// Fraction of light transmitted through the surface (0 = opaque, 1 = clear).
    #[serde(default)]
    pub transparency: f64,
    /// Index of refraction of the material (1.0 = air, 1.5 = glass, 1.33 = water).
    #[serde(default = "default_refractive_index")]
    pub refractive_index: f64,
    /// Optional procedural pattern that overrides `albedo` across the surface.
    #[serde(default)]
    pub pattern: Option<Pattern>,
    // later: emissive
}

impl Material {
    /// A matte surface: diffuse only, no specular highlight or reflection.
    pub fn matte(albedo: Color) -> Self {
        Self {
            albedo,
            specular: [0.0, 0.0, 0.0],
            shininess: default_shininess(),
            reflectivity: 0.0,
            transparency: 0.0,
            refractive_index: default_refractive_index(),
            pattern: None,
        }
    }

    /// A glossy surface: diffuse plus a white specular highlight.
    pub fn glossy(albedo: Color, shininess: f64) -> Self {
        Self {
            albedo,
            specular: [1.0, 1.0, 1.0],
            shininess,
            reflectivity: 0.0,
            transparency: 0.0,
            refractive_index: default_refractive_index(),
            pattern: None,
        }
    }

    /// A mirror-like surface: fully reflective.
    pub fn mirror(albedo: Color) -> Self {
        Self {
            albedo,
            specular: [1.0, 1.0, 1.0],
            shininess: 100.0,
            reflectivity: 1.0,
            transparency: 0.0,
            refractive_index: default_refractive_index(),
            pattern: None,
        }
    }

    /// A transparent surface with the given refractive index.
    pub fn transparent(albedo: Color, refractive_index: f64) -> Self {
        Self {
            albedo,
            specular: [1.0, 1.0, 1.0],
            shininess: 100.0,
            reflectivity: 0.0,
            transparency: 1.0,
            refractive_index,
            pattern: None,
        }
    }

    /// Glass: transparent with refractive index 1.5.
    pub fn glass(albedo: Color) -> Self {
        Self::transparent(albedo, 1.5)
    }

    /// Water: transparent with refractive index 1.33.
    pub fn water(albedo: Color) -> Self {
        Self::transparent(albedo, 1.33)
    }

    /// The surface color at UV coordinates `(u, v)`, resolving any pattern.
    pub fn albedo_at(&self, u: f64, v: f64) -> Color {
        match self.pattern {
            Some(Pattern::Checker(checker)) => checker.color_at(u, v),
            None => self.albedo,
        }
    }

    /// Convert all sRGB-authored colors in the material to linear.
    pub fn linearize_colors(&mut self) {
        self.albedo = color_to_linear(self.albedo);
        self.specular = color_to_linear(self.specular);
        if let Some(pattern) = &mut self.pattern {
            pattern.linearize_colors();
        }
    }
}

impl Default for Material {
    fn default() -> Self {
        Self::matte(default_color())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_preset_is_transparent() {
        let glass = Material::glass([1.0, 1.0, 1.0]);
        assert_eq!(glass.transparency, 1.0);
        assert_eq!(glass.refractive_index, 1.5);
    }

    #[test]
    fn water_preset_has_water_ior() {
        let water = Material::water([1.0, 1.0, 1.0]);
        assert_eq!(water.transparency, 1.0);
        assert_eq!(water.refractive_index, 1.33);
    }

    fn checker(scale: f64) -> Checker {
        Checker {
            color_a: [1.0, 0.0, 0.0],
            color_b: [0.0, 0.0, 1.0],
            scale,
        }
    }

    #[test]
    fn checker_alternates_colors() {
        let checker = checker(1.0);
        assert_eq!(checker.color_at(0.5, 0.5), [1.0, 0.0, 0.0]);
        assert_eq!(checker.color_at(1.5, 0.5), [0.0, 0.0, 1.0]);
        assert_eq!(checker.color_at(0.5, 1.5), [0.0, 0.0, 1.0]);
        assert_eq!(checker.color_at(1.5, 1.5), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn checker_handles_negative_coordinates() {
        let checker = checker(1.0);
        assert_eq!(checker.color_at(-0.5, -0.5), [1.0, 0.0, 0.0]);
        assert_eq!(checker.color_at(-1.5, -0.5), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn checker_scale_controls_cell_size() {
        let checker = checker(2.0);
        assert_eq!(checker.color_at(1.5, 0.5), [1.0, 0.0, 0.0]);
        assert_eq!(checker.color_at(2.5, 0.5), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn material_albedo_at_uses_pattern() {
        let mut material = Material::matte([0.0, 1.0, 0.0]);
        material.pattern = Some(Pattern::Checker(checker(1.0)));
        assert_eq!(material.albedo_at(0.5, 0.5), [1.0, 0.0, 0.0]);
        assert_eq!(material.albedo_at(1.5, 0.5), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn linearize_colors_converts_pattern_colors() {
        let mut material = Material::matte([1.0, 1.0, 1.0]);
        material.pattern = Some(Pattern::Checker(Checker {
            color_a: [0.5, 0.5, 0.5],
            color_b: [1.0, 0.5, 0.0],
            scale: 1.0,
        }));
        material.linearize_colors();
        let Some(Pattern::Checker(checker)) = material.pattern else {
            panic!("expected a checker pattern");
        };
        assert!((checker.color_a[0] - color_to_linear([0.5, 0.5, 0.5])[0]).abs() < 1e-9);
        assert!((checker.color_b[1] - color_to_linear([1.0, 0.5, 0.0])[1]).abs() < 1e-9);
    }
}
