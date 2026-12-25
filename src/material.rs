//! Surface materials and their presets.

use serde::Deserialize;

use crate::color::Color;

pub(crate) fn default_color() -> Color {
    [1.0, 1.0, 1.0]
}

fn default_shininess() -> f64 {
    1.0
}

/// How a surface responds to light.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Material {
    #[serde(default = "default_color")]
    #[serde(alias = "color")]
    pub albedo: Color,
    #[serde(default)]
    pub specular: Color,
    #[serde(default = "default_shininess")]
    pub shininess: f64,
    #[serde(default)]
    pub reflectivity: f64,
    // later: transparency, refractive_index, emissive
}

impl Material {
    /// A matte surface: diffuse only, no specular highlight or reflection.
    pub fn matte(albedo: Color) -> Self {
        Self {
            albedo,
            specular: [0.0, 0.0, 0.0],
            shininess: default_shininess(),
            reflectivity: 0.0,
        }
    }

    /// A glossy surface: diffuse plus a white specular highlight.
    pub fn glossy(albedo: Color, shininess: f64) -> Self {
        Self {
            albedo,
            specular: [1.0, 1.0, 1.0],
            shininess,
            reflectivity: 0.0,
        }
    }

    /// A mirror-like surface: fully reflective.
    pub fn mirror(albedo: Color) -> Self {
        Self {
            albedo,
            specular: [1.0, 1.0, 1.0],
            shininess: 100.0,
            reflectivity: 1.0,
        }
    }
}

impl Default for Material {
    fn default() -> Self {
        Self::matte(default_color())
    }
}
