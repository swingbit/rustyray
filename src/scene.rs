//! The scene description: what the renderer needs to draw an image.
//!
//! These types mirror the YAML scene file and are deserialized with `serde`.
//! New object types (triangles, meshes, ...) can be added to [`Object`] as the
//! ray tracer grows.

use std::collections::HashMap;

use serde::Deserialize;

use crate::color::{color_to_linear, Color};
use crate::generator::Generator;
use crate::material::{default_color, Material};
use crate::math::Vec3;
use crate::transform::{Affine, Transform};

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
    /// Reusable named materials and objects.
    #[serde(default)]
    pub definitions: Definitions,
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
    /// Expand named object instances into concrete objects.
    ///
    /// Material references are resolved while parsing YAML. This pass replaces
    /// every `instance` with the referenced definition wrapped in its
    /// transform, and reports unknown names and cycles.
    pub fn resolve_definitions(&mut self) -> Result<(), String> {
        let raw_definitions = std::mem::take(&mut self.definitions.objects);
        let mut resolved: HashMap<String, Object> = HashMap::new();
        let mut stack = Vec::new();

        for name in raw_definitions.keys() {
            resolve_definition(name, &raw_definitions, &mut resolved, &mut stack)?;
        }

        let objects = std::mem::take(&mut self.objects);
        let mut resolved_objects = Vec::with_capacity(objects.len());
        for object in objects {
            resolved_objects.push(resolve_object(
                object,
                &raw_definitions,
                &mut resolved,
                &mut stack,
            )?);
        }
        self.objects = resolved_objects;

        self.definitions.objects = resolved
            .into_iter()
            .map(|(name, object)| (name, ObjectDefinition::Single(object)))
            .collect();
        Ok(())
    }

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
        for material in self.definitions.materials.values_mut() {
            material.linearize_colors();
        }
        for definition in self.definitions.objects.values_mut() {
            definition.linearize_colors();
        }
        for object in &mut self.objects {
            object.linearize_colors();
        }
    }
}

/// Reusable named materials and objects.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Definitions {
    /// Named materials that objects can reference by name.
    #[serde(default)]
    pub materials: HashMap<String, Material>,
    /// Named objects that can be instantiated with a transform.
    #[serde(default)]
    pub objects: HashMap<String, ObjectDefinition>,
}

/// A named object definition: either a single object or a group.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ObjectDefinition {
    /// A single object.
    Single(Object),
    /// A list of objects treated as a group.
    Group(Vec<Object>),
}

impl ObjectDefinition {
    fn linearize_colors(&mut self) {
        match self {
            ObjectDefinition::Single(object) => object.linearize_colors(),
            ObjectDefinition::Group(objects) => {
                for object in objects {
                    object.linearize_colors();
                }
            }
        }
    }
}

fn resolve_definition(
    name: &str,
    raw: &HashMap<String, ObjectDefinition>,
    resolved: &mut HashMap<String, Object>,
    stack: &mut Vec<String>,
) -> Result<Object, String> {
    if let Some(object) = resolved.get(name) {
        return Ok(object.clone());
    }
    if stack.iter().any(|entry| entry == name) {
        return Err(format!("cyclic object definition involving '{name}'"));
    }
    let definition = raw
        .get(name)
        .ok_or_else(|| format!("unknown object definition '{name}'"))?;

    stack.push(name.to_string());
    let object = match definition {
        ObjectDefinition::Single(object) => {
            resolve_object(object.clone(), raw, resolved, stack)?
        }
        ObjectDefinition::Group(objects) => {
            let mut children = Vec::with_capacity(objects.len());
            for object in objects {
                children.push(resolve_object(object.clone(), raw, resolved, stack)?);
            }
            Object::Group(Group { objects: children })
        }
    };
    stack.pop();

    resolved.insert(name.to_string(), object.clone());
    Ok(object)
}

fn resolve_object(
    object: Object,
    raw: &HashMap<String, ObjectDefinition>,
    resolved: &mut HashMap<String, Object>,
    stack: &mut Vec<String>,
) -> Result<Object, String> {
    match object {
        Object::Instance(instance) => {
            let inner = resolve_definition(&instance.definition, raw, resolved, stack)?;
            if instance.transform.is_identity() {
                Ok(inner)
            } else {
                Ok(Object::Transformed(TransformedObject::new(
                    instance.transform,
                    inner,
                )))
            }
        }
        Object::Transformed(transformed) => {
            let TransformedObject {
                transform, object, ..
            } = transformed;
            let inner = resolve_object(*object, raw, resolved, stack)?;
            Ok(Object::Transformed(TransformedObject::new(
                transform, inner,
            )))
        }
        Object::Group(group) => {
            let mut children = Vec::with_capacity(group.objects.len());
            for child in group.objects {
                children.push(resolve_object(child, raw, resolved, stack)?);
            }
            Ok(Object::Group(Group { objects: children }))
        }
        other => Ok(other),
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
    /// A reference to a named definition, resolved when the scene loads.
    Instance(Instance),
    /// An object placed with a transform.
    #[serde(rename = "transform")]
    Transformed(TransformedObject),
    /// A group of objects treated as one.
    Group(Group),
}

impl Object {
    /// Convert all sRGB-authored colors in this object to linear.
    pub fn linearize_colors(&mut self) {
        match self {
            Object::Sphere(sphere) => sphere.material.linearize_colors(),
            Object::Plane(plane) => plane.material.linearize_colors(),
            Object::Box(box_shape) => box_shape.material.linearize_colors(),
            Object::Cylinder(cylinder) => cylinder.material.linearize_colors(),
            Object::Cone(cone) => cone.material.linearize_colors(),
            Object::Disk(disk) => disk.material.linearize_colors(),
            Object::Transformed(transformed) => transformed.object.linearize_colors(),
            Object::Group(group) => {
                for object in &mut group.objects {
                    object.linearize_colors();
                }
            }
            Object::Instance(_) => {}
        }
    }
}

/// A reference to a named object definition, optionally transformed.
#[derive(Debug, Clone, Deserialize)]
pub struct Instance {
    /// Name of the definition to instantiate.
    pub definition: String,
    /// Transform applied to the definition (default identity).
    #[serde(default)]
    pub transform: Transform,
}

/// An object placed with a transform.
#[derive(Debug, Clone, Deserialize)]
#[serde(from = "RawTransformedObject")]
pub struct TransformedObject {
    /// The authored transform.
    pub transform: Transform,
    /// Precomputed forward and inverse matrices.
    pub affine: Affine,
    /// The object being transformed.
    pub object: Box<Object>,
}

#[derive(Deserialize)]
struct RawTransformedObject {
    #[serde(default)]
    transform: Transform,
    object: Box<Object>,
}

impl From<RawTransformedObject> for TransformedObject {
    fn from(raw: RawTransformedObject) -> Self {
        Self::new(raw.transform, *raw.object)
    }
}

impl TransformedObject {
    /// Wrap `object` in `transform`, precomputing the affine matrices.
    pub fn new(transform: Transform, object: Object) -> Self {
        Self {
            affine: transform.to_affine(),
            transform,
            object: Box::new(object),
        }
    }
}

/// A group of objects treated as a single object.
#[derive(Debug, Clone, Deserialize)]
pub struct Group {
    /// The objects in the group.
    pub objects: Vec<Object>,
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
