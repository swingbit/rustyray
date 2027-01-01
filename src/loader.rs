//! Loading a [`Scene`] from a YAML file.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde_yaml_ng::{Mapping, Value};

use crate::scene::Scene;

/// Errors that can occur while loading a scene file.
#[derive(Debug)]
pub enum SceneError {
    /// The file could not be read.
    Io {
        /// Path of the file that could not be read.
        path: PathBuf,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// The file was read but is not valid scene YAML.
    Parse {
        /// Path of the file that could not be parsed.
        path: PathBuf,
        /// Underlying YAML parse error.
        source: serde_yaml_ng::Error,
    },
    /// Scene YAML supplied directly (for example by the web interface) is invalid.
    ParseText {
        /// Underlying YAML parse error.
        source: serde_yaml_ng::Error,
    },
    /// The scene parsed but references an unknown definition or contains a cycle.
    Resolve {
        /// Description of the resolution error.
        message: String,
    },
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SceneError::Io { path, source } => {
                write!(f, "could not read scene file '{}': {source}", path.display())
            }
            SceneError::Parse { path, source } => {
                write!(f, "could not parse scene file '{}': {source}", path.display())
            }
            SceneError::ParseText { source } => {
                write!(f, "could not parse scene: {source}")
            }
            SceneError::Resolve { message } => {
                write!(f, "could not resolve scene definitions: {message}")
            }
        }
    }
}

impl std::error::Error for SceneError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SceneError::Io { source, .. } => Some(source),
            SceneError::Parse { source, .. } => Some(source),
            SceneError::ParseText { source } => Some(source),
            SceneError::Resolve { .. } => None,
        }
    }
}

/// Parse scene YAML, resolve definitions, expand generators, and convert sRGB
/// colors to linear.
fn parse_scene_yaml(yaml: &str) -> Result<Scene, SceneError> {
    let mut value: Value =
        serde_yaml_ng::from_str(yaml).map_err(|source| SceneError::ParseText { source })?;
    resolve_material_references(&mut value).map_err(|message| SceneError::Resolve { message })?;
    let mut scene: Scene =
        serde_yaml_ng::from_value(value).map_err(|source| SceneError::ParseText { source })?;
    scene
        .resolve_definitions()
        .map_err(|message| SceneError::Resolve { message })?;
    scene.expand_generators();
    scene.linearize_colors();
    Ok(scene)
}

/// Read and parse a scene from a YAML file.
pub fn load_scene(path: impl AsRef<Path>) -> Result<Scene, SceneError> {
    let path = path.as_ref();

    let contents = fs::read_to_string(path).map_err(|source| SceneError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    parse_scene_yaml(&contents).map_err(|error| match error {
        SceneError::ParseText { source } => SceneError::Parse {
            path: path.to_path_buf(),
            source,
        },
        other => other,
    })
}

/// Parse a scene from YAML text.
pub fn parse_scene(yaml: &str) -> Result<Scene, SceneError> {
    parse_scene_yaml(yaml)
}

/// Replace named material references with the definitions from
/// `definitions.materials`.
fn resolve_material_references(value: &mut Value) -> Result<(), String> {
    let materials = value
        .get("definitions")
        .and_then(|definitions| definitions.get("materials"))
        .and_then(Value::as_mapping)
        .cloned();
    let Some(materials) = materials else {
        return Ok(());
    };

    if let Some(objects) = value.get_mut("objects") {
        resolve_materials_in_value(objects, &materials)?;
    }
    if let Some(definitions) = value.get_mut("definitions") {
        if let Some(objects) = definitions.get_mut("objects") {
            resolve_materials_in_value(objects, &materials)?;
        }
    }
    if let Some(generators) = value.get_mut("generators") {
        resolve_materials_in_value(generators, &materials)?;
    }
    Ok(())
}

/// Walk a YAML value, replacing `material: name` and `materials: [name, ...]`
/// entries with the matching material definitions.
fn resolve_materials_in_value(value: &mut Value, materials: &Mapping) -> Result<(), String> {
    match value {
        Value::Mapping(mapping) => {
            if let Some(material) = mapping.get_mut("material") {
                if let Some(name) = material.as_str() {
                    let resolved = lookup_material(name, materials)?;
                    *material = resolved;
                } else {
                    resolve_materials_in_value(material, materials)?;
                }
            }
            if let Some(Value::Sequence(sequence)) = mapping.get_mut("materials") {
                for item in sequence {
                    if let Some(name) = item.as_str() {
                        let resolved = lookup_material(name, materials)?;
                        *item = resolved;
                    } else {
                        resolve_materials_in_value(item, materials)?;
                    }
                }
            }
            for (key, child) in mapping.iter_mut() {
                if key.as_str() == Some("material") || key.as_str() == Some("materials") {
                    continue;
                }
                resolve_materials_in_value(child, materials)?;
            }
        }
        Value::Sequence(sequence) => {
            for item in sequence {
                resolve_materials_in_value(item, materials)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn lookup_material(name: &str, materials: &Mapping) -> Result<Value, String> {
    materials
        .get(name)
        .cloned()
        .ok_or_else(|| format!("unknown material '{name}'"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::srgb_to_linear;
    use crate::scene::Object;

    #[test]
    fn loads_the_bundled_sample_scene() {
        let scene = load_scene("scenes/simple.yaml").expect("sample scene should load");
        assert_eq!(scene.image.width, 800);
        assert_eq!(scene.image.height, 600);
        assert_eq!(scene.objects.len(), 4);
        assert_eq!(scene.lights.len(), 1);
    }

    #[test]
    fn loads_the_showcase_scene() {
        let scene = load_scene("scenes/showcase.yaml").expect("showcase scene should load");
        assert_eq!(scene.image.width, 800);
        assert_eq!(scene.image.height, 600);
        assert_eq!(scene.objects.len(), 8);
        assert_eq!(scene.lights.len(), 3);
        assert_eq!(scene.camera.aperture, 0.1);
        assert_eq!(scene.camera.focus_distance, 6.2);
    }

    #[test]
    fn loads_the_instances_scene() {
        let scene = load_scene("scenes/instances.yaml").expect("instances scene should load");
        assert_eq!(scene.image.width, 800);
        assert_eq!(scene.image.height, 600);
        assert_eq!(scene.lights.len(), 2);
        assert_eq!(scene.objects.len(), 6);
        assert!(scene.objects[1..]
            .iter()
            .all(|object| matches!(object, Object::Transformed(_))));
    }

    #[test]
    fn loads_the_box_of_spheres_scene() {
        let scene =
            load_scene("scenes/box_of_spheres.yaml").expect("box of spheres scene should load");
        assert_eq!(scene.image.width, 800);
        assert_eq!(scene.image.height, 600);
        assert_eq!(scene.lights.len(), 3);
        assert!(scene.generators.is_empty());
        assert!(scene.objects.len() > 4);
        assert!(scene.objects[4..]
            .iter()
            .all(|object| matches!(object, Object::Sphere(_))));
    }

    #[test]
    fn expands_sphere_scatter_generators_from_yaml() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
objects: []
generators:
  - type: sphere_scatter
    region:
      type: box
      center: [0.0, 0.0, 0.0]
      size: [2.0, 2.0, 2.0]
    count: 5
    radius: [0.1, 0.1]
    seed: 7
    materials:
      - color: red
lights: []
"#;
        let scene = parse_scene(yaml).expect("scene with a generator should parse");
        assert!(scene.generators.is_empty());
        assert_eq!(scene.objects.len(), 5);
        for object in &scene.objects {
            let Object::Sphere(sphere) = object else {
                panic!("expected a sphere");
            };
            assert!((sphere.radius - 0.1).abs() < 1e-9);
            assert!((sphere.material.albedo[0] - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn parses_scene_from_yaml_text() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
  up: [0.0, 1.0, 0.0]
  fov_degrees: 60.0
image:
  width: 10
  height: 10
background: [0.1, 0.1, 0.15]
objects: []
lights: []
"#;
        let scene = parse_scene(yaml).expect("inline scene should parse");
        assert_eq!(scene.image.width, 10);
        assert!((scene.background[0] - srgb_to_linear(0.1)).abs() < 1e-9);
        assert_eq!(scene.camera.aperture, 0.0);
        assert_eq!(scene.camera.focus_distance, 0.0);
    }

    #[test]
    fn parses_camera_depth_of_field_settings() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
  aperture: 0.2
  focus_distance: 3.0
image:
  width: 10
  height: 10
objects: []
lights: []
"#;
        let scene = parse_scene(yaml).expect("scene with depth of field should parse");
        assert_eq!(scene.camera.aperture, 0.2);
        assert_eq!(scene.camera.focus_distance, 3.0);
    }

    #[test]
    fn linearizes_srgb_colors_on_load() {
        let scene = load_scene("scenes/simple.yaml").expect("sample scene should load");
        assert!((scene.background[0] - srgb_to_linear(0.1)).abs() < 1e-9);
        assert!((scene.background[2] - srgb_to_linear(0.15)).abs() < 1e-9);

        let red = match &scene.objects[0] {
            Object::Sphere(sphere) => sphere.material.albedo,
            _ => panic!("expected the first object to be a sphere"),
        };
        assert!((red[1] - srgb_to_linear(0.2)).abs() < 1e-9);

        // The plane uses the named color "gray".
        let plane = match &scene.objects[3] {
            Object::Plane(plane) => plane.material.albedo,
            _ => panic!("expected the last object to be a plane"),
        };
        assert!((plane[0] - srgb_to_linear(0.5)).abs() < 1e-9);
    }

    #[test]
    fn parses_new_shapes_from_yaml() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
objects:
  - type: box
    center: [0.0, 0.0, -5.0]
    size: [1.0, 2.0, 3.0]
    material:
      color: red
  - type: cylinder
    center: [0.0, 0.0, -5.0]
    radius: 1.0
    height: 2.0
    material:
      color: green
  - type: cone
    center: [0.0, 0.0, -5.0]
    radius: 1.0
    height: 2.0
    axis: [1.0, 0.0, 0.0]
    material:
      color: blue
  - type: disk
    center: [0.0, 0.0, -5.0]
    normal: [0.0, 1.0, 0.0]
    radius: 1.0
    material:
      color: white
lights: []
"#;
        let scene = parse_scene(yaml).expect("scene with new shapes should parse");
        assert_eq!(scene.objects.len(), 4);

        match &scene.objects[0] {
            Object::Box(box_shape) => {
                assert_eq!(box_shape.size, [1.0, 2.0, 3.0]);
                assert!((box_shape.material.albedo[0] - 1.0).abs() < 1e-9);
            }
            _ => panic!("expected a box"),
        }
        match &scene.objects[1] {
            Object::Cylinder(cylinder) => {
                assert_eq!(cylinder.axis, [0.0, 1.0, 0.0]);
                assert!((cylinder.material.albedo[1] - 1.0).abs() < 1e-9);
            }
            _ => panic!("expected a cylinder"),
        }
        match &scene.objects[2] {
            Object::Cone(cone) => {
                assert_eq!(cone.axis, [1.0, 0.0, 0.0]);
                assert!((cone.material.albedo[2] - 1.0).abs() < 1e-9);
            }
            _ => panic!("expected a cone"),
        }
        match &scene.objects[3] {
            Object::Disk(disk) => {
                assert_eq!(disk.normal, [0.0, 1.0, 0.0]);
                assert!((disk.material.albedo[0] - 1.0).abs() < 1e-9);
            }
            _ => panic!("expected a disk"),
        }
    }

    #[test]
    fn parses_checker_pattern_and_linearizes_colors() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
objects:
  - type: plane
    point: [0.0, -1.0, 0.0]
    normal: [0.0, 1.0, 0.0]
    material:
      pattern:
        type: checker
        color_a: white
        color_b: gray
        scale: 0.5
lights: []
"#;
        let scene = parse_scene(yaml).expect("scene with a checker pattern should parse");
        let material = match &scene.objects[0] {
            Object::Plane(plane) => plane.material,
            _ => panic!("expected a plane"),
        };
        let Some(crate::material::Pattern::Checker(checker)) = material.pattern else {
            panic!("expected a checker pattern");
        };
        assert_eq!(checker.scale, 0.5);
        assert!((checker.color_a[0] - 1.0).abs() < 1e-9);
        assert!((checker.color_b[0] - srgb_to_linear(0.5)).abs() < 1e-9);
    }

    #[test]
    fn resolves_named_materials_and_instances() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
definitions:
  materials:
    red:
      color: red
  objects:
    ball:
      type: sphere
      center: [0.0, 0.0, 0.0]
      radius: 1.0
      material: red
objects:
  - type: instance
    definition: ball
    transform:
      translate: [2.0, 0.0, 0.0]
      scale: 0.5
lights: []
"#;
        let scene = parse_scene(yaml).expect("scene with definitions should parse");
        assert_eq!(scene.objects.len(), 1);

        let Object::Transformed(transformed) = &scene.objects[0] else {
            panic!("expected a transformed instance");
        };
        assert_eq!(transformed.transform.translate, [2.0, 0.0, 0.0]);
        assert_eq!(transformed.transform.scale, [0.5, 0.5, 0.5]);

        let Object::Sphere(sphere) = transformed.object.as_ref() else {
            panic!("expected a sphere definition");
        };
        assert_eq!(sphere.radius, 1.0);
        assert!((sphere.material.albedo[0] - 1.0).abs() < 1e-9);
        assert!(sphere.material.albedo[1].abs() < 1e-9);

        let red = scene
            .definitions
            .materials
            .get("red")
            .expect("named material should be kept");
        assert!((red.albedo[0] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn resolves_group_definitions() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
definitions:
  objects:
    pair:
      - type: sphere
        center: [-1.0, 0.0, 0.0]
        radius: 0.5
        material:
          color: red
      - type: sphere
        center: [1.0, 0.0, 0.0]
        radius: 0.5
        material:
          color: blue
objects:
  - type: instance
    definition: pair
    transform:
      translate: [0.0, 1.0, 0.0]
lights: []
"#;
        let scene = parse_scene(yaml).expect("scene with a group definition should parse");
        let Object::Transformed(transformed) = &scene.objects[0] else {
            panic!("expected a transformed group");
        };
        let Object::Group(group) = transformed.object.as_ref() else {
            panic!("expected a group");
        };
        assert_eq!(group.objects.len(), 2);
    }

    #[test]
    fn rejects_unknown_material() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
objects:
  - type: sphere
    center: [0.0, 0.0, 0.0]
    radius: 1.0
    material: missing
lights: []
"#;
        let error = parse_scene(yaml).expect_err("unknown material should fail");
        assert!(matches!(error, SceneError::Resolve { .. }));
        assert!(error.to_string().contains("unknown material 'missing'"));
    }

    #[test]
    fn rejects_unknown_definition() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
objects:
  - type: instance
    definition: missing
lights: []
"#;
        let error = parse_scene(yaml).expect_err("unknown definition should fail");
        assert!(matches!(error, SceneError::Resolve { .. }));
        assert!(error
            .to_string()
            .contains("unknown object definition 'missing'"));
    }

    #[test]
    fn rejects_cyclic_definitions() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
definitions:
  objects:
    a:
      type: instance
      definition: b
    b:
      type: instance
      definition: a
objects:
  - type: instance
    definition: a
lights: []
"#;
        let error = parse_scene(yaml).expect_err("cyclic definitions should fail");
        assert!(matches!(error, SceneError::Resolve { .. }));
        assert!(error.to_string().contains("cyclic"));
    }

    #[test]
    fn resolves_named_materials_in_generators() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
definitions:
  materials:
    red:
      color: red
objects: []
generators:
  - type: sphere_scatter
    region:
      type: box
      center: [0.0, 0.0, 0.0]
      size: [2.0, 2.0, 2.0]
    count: 2
    radius: [0.1, 0.1]
    seed: 1
    materials:
      - red
lights: []
"#;
        let scene = parse_scene(yaml).expect("generator with a named material should parse");
        assert_eq!(scene.objects.len(), 2);
        for object in &scene.objects {
            let Object::Sphere(sphere) = object else {
                panic!("expected a sphere");
            };
            assert!((sphere.material.albedo[0] - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn parses_transform_and_group_objects() {
        let yaml = r#"
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
image:
  width: 10
  height: 10
objects:
  - type: transform
    transform:
      translate: [1.0, 0.0, 0.0]
    object:
      type: sphere
      center: [0.0, 0.0, 0.0]
      radius: 1.0
      material:
        color: red
  - type: group
    objects:
      - type: sphere
        center: [0.0, 0.0, 0.0]
        radius: 0.5
        material:
          color: green
      - type: sphere
        center: [1.0, 0.0, 0.0]
        radius: 0.5
        material:
          color: blue
lights: []
"#;
        let scene = parse_scene(yaml).expect("scene with transform and group should parse");
        assert!(matches!(&scene.objects[0], Object::Transformed(_)));
        let Object::Group(group) = &scene.objects[1] else {
            panic!("expected a group");
        };
        assert_eq!(group.objects.len(), 2);
    }
}
