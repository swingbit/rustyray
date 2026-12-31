//! The scene description: what the renderer needs to draw an image.
//!
//! These types mirror the YAML scene file and are deserialized with `serde`.
//! New object types (triangles, meshes, ...) can be added to [`Object`] as the
//! ray tracer grows.

use serde::Deserialize;

use crate::color::{color_to_linear, Color};
use crate::generator::Generator;
use crate::material::{default_color, Material};
use crate::math::Vec3;

/// A complete scene loaded from a YAML file.
#[derive(Debug, Clone, Deserialize)]
pub struct Scene {
    /// Camera position, orientation, and lens settings.
    pub camera: Camera,
    /// Output image dimensions.
    pub image: ImageSettings,
    /// Color used when a ray hits nothing.
    #[serde(default = "default_background")]
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub background: Color,
    /// Objects that rays can hit.
    #[serde(default)]
    pub objects: Vec<Object>,
    /// Procedural generators expanded into `objects` when the scene is loaded.
    #[serde(default)]
    pub generators: Vec<Generator>,
    /// Light sources that illuminate the objects.
    #[serde(default)]
    pub lights: Vec<Light>,
}

fn default_background() -> Color {
    [0.0, 0.0, 0.0]
}

impl Scene {
    /// Expand procedural generators into concrete objects.
    ///
    /// Generated objects are appended to `objects` and the generator list is
    /// cleared. Call this before [`Scene::linearize_colors`] so generated
    /// materials are linearized too.
    pub fn expand_generators(&mut self) {
        let generators = std::mem::take(&mut self.generators);
        for generator in &generators {
            let generated = generator.expand(&self.objects);
            self.objects.extend(generated);
        }
    }

    /// Convert all sRGB-authored colors in the scene to linear.
    pub fn linearize_colors(&mut self) {
        self.background = color_to_linear(self.background);
        for light in &mut self.lights {
            light.color = color_to_linear(light.color);
        }
        for object in &mut self.objects {
            object.material_mut().linearize_colors();
        }
    }
}

/// Where the camera is and where it looks.
#[derive(Debug, Clone, Deserialize)]
pub struct Camera {
    /// World-space position of the camera.
    pub position: [f64; 3],
    /// World-space point the camera is aimed at.
    pub look_at: [f64; 3],
    /// Approximate up direction (default `[0, 1, 0]`).
    #[serde(default = "default_up")]
    pub up: [f64; 3],
    /// Vertical field of view in degrees (default `60.0`).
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
    /// Camera position as a vector.
    pub fn position(&self) -> Vec3 {
        Vec3::from_array(self.position)
    }

    /// Look-at target as a vector.
    pub fn look_at(&self) -> Vec3 {
        Vec3::from_array(self.look_at)
    }

    /// Up direction as a vector.
    pub fn up(&self) -> Vec3 {
        Vec3::from_array(self.up)
    }
}

/// Output image dimensions in pixels.
#[derive(Debug, Clone, Deserialize)]
pub struct ImageSettings {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
}

/// Anything that can be hit by a ray.
///
/// The `type` field in YAML selects the variant, e.g. `type: sphere`.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Object {
    /// A sphere.
    Sphere(Sphere),
    /// An infinite plane.
    Plane(Plane),
    /// An axis-aligned box.
    Box(BoxShape),
    /// A finite cylinder.
    Cylinder(Cylinder),
    /// A finite cone.
    Cone(Cone),
    /// A flat circular disk.
    Disk(Disk),
}

impl Object {
    /// The material of this object.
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

    /// Mutable access to the material of this object.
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
    /// Center of the sphere.
    pub center: [f64; 3],
    /// Sphere radius.
    pub radius: f64,
    /// Surface material.
    pub material: Material,
}

/// A plane primitive.
#[derive(Debug, Clone, Deserialize)]
pub struct Plane {
    /// A point on the plane.
    pub point: [f64; 3],
    /// Plane normal (need not be unit length).
    pub normal: [f64; 3],
    /// Surface material.
    pub material: Material,
}

/// An axis-aligned box primitive.
#[derive(Debug, Clone, Deserialize)]
pub struct BoxShape {
    /// Center of the box.
    pub center: [f64; 3],
    /// Full extents along the X, Y, and Z axes.
    pub size: [f64; 3],
    /// Surface material.
    pub material: Material,
}

/// A finite cylinder primitive.
///
/// The cylinder is centered at `center`, extends `height / 2` in both
/// directions along `axis`, and has radius `radius`.
#[derive(Debug, Clone, Deserialize)]
pub struct Cylinder {
    /// Center of the cylinder.
    pub center: [f64; 3],
    /// Cylinder radius.
    pub radius: f64,
    /// Total height along `axis`.
    pub height: f64,
    /// Axis direction (default `[0, 1, 0]`).
    #[serde(default = "default_axis")]
    pub axis: [f64; 3],
    /// Surface material.
    pub material: Material,
}

/// A finite cone primitive.
///
/// The base is at `center - axis * height / 2` and the apex is at
/// `center + axis * height / 2`.
#[derive(Debug, Clone, Deserialize)]
pub struct Cone {
    /// Center of the cone.
    pub center: [f64; 3],
    /// Radius of the base.
    pub radius: f64,
    /// Total height along `axis`.
    pub height: f64,
    /// Axis direction (default `[0, 1, 0]`).
    #[serde(default = "default_axis")]
    pub axis: [f64; 3],
    /// Surface material.
    pub material: Material,
}

/// A flat circular disk primitive.
#[derive(Debug, Clone, Deserialize)]
pub struct Disk {
    /// Center of the disk.
    pub center: [f64; 3],
    /// Disk normal (need not be unit length).
    pub normal: [f64; 3],
    /// Disk radius.
    pub radius: f64,
    /// Surface material.
    pub material: Material,
}

fn default_axis() -> [f64; 3] {
    [0.0, 1.0, 0.0]
}

impl Sphere {
    /// Sphere center as a vector.
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
    }
}

impl Plane {
    /// A point on the plane as a vector.
    pub fn point(&self) -> Vec3 {
        Vec3::from_array(self.point)
    }

    /// Plane normal as a vector.
    pub fn normal(&self) -> Vec3 {
        Vec3::from_array(self.normal)
    }
}

impl BoxShape {
    /// Box center as a vector.
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
    }

    /// Box extents as a vector.
    pub fn size(&self) -> Vec3 {
        Vec3::from_array(self.size)
    }
}

impl Cylinder {
    /// Cylinder center as a vector.
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
    }

    /// Cylinder axis as a vector.
    pub fn axis(&self) -> Vec3 {
        Vec3::from_array(self.axis)
    }
}

impl Cone {
    /// Cone center as a vector.
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
    }

    /// Cone axis as a vector.
    pub fn axis(&self) -> Vec3 {
        Vec3::from_array(self.axis)
    }
}

impl Disk {
    /// Disk center as a vector.
    pub fn center(&self) -> Vec3 {
        Vec3::from_array(self.center)
    }

    /// Disk normal as a vector.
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
    /// World-space position of the light.
    pub position: [f64; 3],
    /// Light color (default white).
    #[serde(default = "default_color")]
    #[serde(deserialize_with = "crate::color::deserialize_color")]
    pub color: Color,
    /// Brightness multiplier (default `1.0`).
    #[serde(default = "default_intensity")]
    pub intensity: f64,
    /// Radius of the spherical area light; `0.0` is a point light.
    #[serde(default)]
    pub radius: f64,
}

fn default_intensity() -> f64 {
    1.0
}

impl Light {
    /// Light position as a vector.
    pub fn position(&self) -> Vec3 {
        Vec3::from_array(self.position)
    }
}
