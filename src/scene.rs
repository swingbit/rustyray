//! The scene description: what the renderer needs to draw an image.
//!
//! These types mirror the JSON scene file and are deserialized with `serde`.
//! New object types (planes, triangles, ...) can be added to [`Object`] as the
//! ray tracer grows.

use serde::Deserialize;

use crate::math::Vec3;

/// A complete scene loaded from a JSON file.
#[derive(Debug, Clone, Deserialize)]
pub struct Scene {
    pub camera: Camera,
    pub image: ImageSettings,
    /// Color used when a ray hits nothing.
    #[serde(default = "default_background")]
    pub background: [f64; 3],
    #[serde(default)]
    pub objects: Vec<Object>,
    #[serde(default)]
    pub lights: Vec<Light>,
}

fn default_background() -> [f64; 3] {
    [0.0, 0.0, 0.0]
}

/// Where the camera is and where it looks.
#[derive(Debug, Clone, Deserialize)]
pub struct Camera {
    pub position: [f64; 3],
    pub look_at: [f64; 3],
    #[serde(default = "default_up")]
    pub up: [f64; 3],
    #[serde(default = "default_fov")]
    pub fov_degrees: f64,
}

fn default_up() -> [f64; 3] {
    [0.0, 1.0, 0.0]
}

fn default_fov() -> f64 {
    60.0
}

impl Camera {
    pub fn position(&self) -> Vec3 {
        Vec3::from_array(self.position)
    }

    pub fn look_at(&self) -> Vec3 {
        Vec3::from_array(self.look_at)
    }

    pub fn up(&self) -> Vec3 {
        Vec3::from_array(self.up)
    }
}

/// Output image dimensions in pixels.
#[derive(Debug, Clone, Deserialize)]
pub struct ImageSettings {
    pub width: u32,
    pub height: u32,
}

/// Anything that can be hit by a ray.
///
/// The `type` field in JSON selects the variant, e.g. `"type": "sphere"`.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Object {
    Sphere(Sphere),
    Plane(Plane),
}

fn default_color() -> [f64; 3] {
    [1.0, 1.0, 1.0]
}

fn default_shininess() -> f64 {
    1.0
}

/// A sphere primitive.
#[derive(Debug, Clone, Deserialize)]
pub struct Sphere {
    pub center: [f64; 3],
    pub radius: f64,
    pub material: Material,
}

/// A plane primitive.
#[derive(Debug, Clone, Deserialize)]
pub struct Plane {
    pub point: [f64; 3],
    pub normal: [f64; 3],
    pub material: Material,
}

impl Sphere {
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
    }
}

impl Plane {
    pub fn point(&self) -> Vec3 {
        Vec3::from_array(self.point)
    }

    pub fn normal(&self) -> Vec3 {
        Vec3::from_array(self.normal)
    }
}

/// A light source.
///
/// A `radius` of `0.0` is a point light (hard shadows). A positive radius
/// makes it a spherical area light, which produces soft shadows.
#[derive(Debug, Clone, Deserialize)]
pub struct Light {
    pub position: [f64; 3],
    #[serde(default = "default_color")]
    pub color: [f64; 3],
    #[serde(default = "default_intensity")]
    pub intensity: f64,
    #[serde(default)]
    pub radius: f64,
}

fn default_intensity() -> f64 {
    1.0
}

impl Light {
    pub fn position(&self) -> Vec3 {
        Vec3::from_array(self.position)
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Material {
    #[serde(default = "default_color")]
    #[serde(alias = "color")]
    pub albedo: [f64; 3],
    #[serde(default)]
    pub specular: [f64; 3],
    #[serde(default = "default_shininess")]
    pub shininess: f64,
    #[serde(default)]
    pub reflectivity: f64,
    // later: transparency, refractive_index, emissive
}

impl Material {
    /// A matte surface: diffuse only, no specular highlight or reflection.
    pub fn matte(albedo: [f64; 3]) -> Self {
        Self {
            albedo,
            specular: [0.0, 0.0, 0.0],
            shininess: default_shininess(),
            reflectivity: 0.0,
        }
    }

    /// A glossy surface: diffuse plus a white specular highlight.
    pub fn glossy(albedo: [f64; 3], shininess: f64) -> Self {
        Self {
            albedo,
            specular: [1.0, 1.0, 1.0],
            shininess,
            reflectivity: 0.0,
        }
    }

    /// A mirror-like surface: fully reflective.
    pub fn mirror(albedo: [f64; 3]) -> Self {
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
