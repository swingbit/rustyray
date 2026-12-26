//! Loading a [`Scene`] from a YAML file.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::scene::Scene;

/// Errors that can occur while loading a scene file.
#[derive(Debug)]
pub enum SceneError {
    /// The file could not be read.
    Io { path: PathBuf, source: std::io::Error },
    /// The file was read but is not valid scene YAML.
    Parse { path: PathBuf, source: serde_yaml_ng::Error },
    /// Scene YAML supplied directly (for example by the web interface) is invalid.
    ParseText { source: serde_yaml_ng::Error },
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
        }
    }
}

impl std::error::Error for SceneError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SceneError::Io { source, .. } => Some(source),
            SceneError::Parse { source, .. } => Some(source),
            SceneError::ParseText { source } => Some(source),
        }
    }
}

fn parse_scene_yaml(yaml: &str) -> Result<Scene, serde_yaml_ng::Error> {
    let mut scene: Scene = serde_yaml_ng::from_str(yaml)?;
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

    parse_scene_yaml(&contents).map_err(|source| SceneError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

/// Parse a scene from YAML text.
pub fn parse_scene(yaml: &str) -> Result<Scene, SceneError> {
    parse_scene_yaml(yaml).map_err(|source| SceneError::ParseText { source })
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
}
