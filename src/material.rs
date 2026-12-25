//! Surface materials and their presets.

use serde::Deserialize;

use crate::color::Color;

pub(crate) fn default_color() -> Color {
    [1.0, 1.0, 1.0]
}

fn default_shininess() -> f64 {
    1.0
}

fn default_refractive_index() -> f64 {
    1.0
}

/// How a surface responds to light.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Material {
    #[serde(default = "default_color")]
    #[serde(alias = "color")]
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub albedo: Color,
    #[serde(default)]
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub specular: Color,
    #[serde(default = "default_shininess")]
    pub shininess: f64,
    #[serde(default)]
    pub reflectivity: f64,
    /// Fraction of light transmitted through the surface (0 = opaque, 1 = clear).
    #[serde(default)]
    pub transparency: f64,
    /// Index of refraction of the material (1.0 = air, 1.5 = glass, 1.33 = water).
    #[serde(default = "default_refractive_index")]
    pub refractive_index: f64,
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
}
