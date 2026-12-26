//! The scene description: what the renderer needs to draw an image.
//!
//! These types mirror the YAML scene file and are deserialized with `serde`.
//! New object types (planes, triangles, ...) can be added to [`Object`] as the
//! ray tracer grows.

use serde::Deserialize;

use crate::color::{color_to_linear, Color};
use crate::material::{default_color, Material};
use crate::math::Vec3;

/// A complete scene loaded from a YAML file.
#[derive(Debug, Clone, Deserialize)]
pub struct Scene {
    pub camera: Camera,
    pub image: ImageSettings,
    /// Color used when a ray hits nothing.
    #[serde(default = "default_background")]
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub background: Color,
    #[serde(default)]
    pub objects: Vec<Object>,
    #[serde(default)]
    pub lights: Vec<Light>,
}

fn default_background() -> Color {
    [0.0, 0.0, 0.0]
}

impl Scene {
    /// Convert all sRGB-authored colors in the scene to linear.
    pub fn linearize_colors(&mut self) {
        self.background = color_to_linear(self.background);
        for light in &mut self.lights {
            light.color = color_to_linear(light.color);
        }
        for object in &mut self.objects {
            let material = object.material_mut();
            material.albedo = color_to_linear(material.albedo);
            material.specular = color_to_linear(material.specular);
        }
    }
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
    /// Lens radius; `0.0` is a pinhole camera (no depth of field).
    #[serde(default)]
    pub aperture: f64,
    /// Distance from the camera to the focal plane; `0.0` focuses on `look_at`.
    #[serde(default)]
    pub focus_distance: f64,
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
/// The `type` field in YAML selects the variant, e.g. `type: sphere`.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Object {
    Sphere(Sphere),
    Plane(Plane),
    Box(BoxShape),
    Cylinder(Cylinder),
    Cone(Cone),
    Disk(Disk),
}

impl Object {
    pub fn material(&self) -> &Material {
        match self {
            Object::Sphere(sphere) => &sphere.material,
            Object::Plane(plane) => &plane.material,
            Object::Box(box_shape) => &box_shape.material,
            Object::Cylinder(cylinder) => &cylinder.material,
            Object::Cone(cone) => &cone.material,
            Object::Disk(disk) => &disk.material,
        }
    }

    pub fn material_mut(&mut self) -> &mut Material {
        match self {
            Object::Sphere(sphere) => &mut sphere.material,
            Object::Plane(plane) => &mut plane.material,
            Object::Box(box_shape) => &mut box_shape.material,
            Object::Cylinder(cylinder) => &mut cylinder.material,
            Object::Cone(cone) => &mut cone.material,
            Object::Disk(disk) => &mut disk.material,
        }
    }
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

/// An axis-aligned box primitive.
#[derive(Debug, Clone, Deserialize)]
pub struct BoxShape {
    pub center: [f64; 3],
    /// Full extents along the X, Y, and Z axes.
    pub size: [f64; 3],
    pub material: Material,
}

/// A finite cylinder primitive.
///
/// The cylinder is centered at `center`, extends `height / 2` in both
/// directions along `axis`, and has radius `radius`.
#[derive(Debug, Clone, Deserialize)]
pub struct Cylinder {
    pub center: [f64; 3],
    pub radius: f64,
    pub height: f64,
    #[serde(default = "default_axis")]
    pub axis: [f64; 3],
    pub material: Material,
}

/// A finite cone primitive.
///
/// The base is at `center - axis * height / 2` and the apex is at
/// `center + axis * height / 2`.
#[derive(Debug, Clone, Deserialize)]
pub struct Cone {
    pub center: [f64; 3],
    pub radius: f64,
    pub height: f64,
    #[serde(default = "default_axis")]
    pub axis: [f64; 3],
    pub material: Material,
}

/// A flat circular disk primitive.
#[derive(Debug, Clone, Deserialize)]
pub struct Disk {
    pub center: [f64; 3],
    pub normal: [f64; 3],
    pub radius: f64,
    pub material: Material,
}

fn default_axis() -> [f64; 3] {
    [0.0, 1.0, 0.0]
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

impl BoxShape {
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
    }

    pub fn size(&self) -> Vec3 {
        Vec3::from_array(self.size)
    }
}

impl Cylinder {
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
    }

    pub fn axis(&self) -> Vec3 {
        Vec3::from_array(self.axis)
    }
}

impl Cone {
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
    }

    pub fn axis(&self) -> Vec3 {
        Vec3::from_array(self.axis)
    }
}

impl Disk {
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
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
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub color: Color,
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
