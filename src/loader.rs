//! Loading a [`Scene`] from a JSON file.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::scene::Scene;

/// Errors that can occur while loading a scene file.
#[derive(Debug)]
pub enum SceneError {
    /// The file could not be read.
    Io { path: PathBuf, source: std::io::Error },
    /// The file was read but is not valid scene JSON.
    Parse { path: PathBuf, source: serde_json::Error },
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
        }
    }
}

impl std::error::Error for SceneError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SceneError::Io { source, .. } => Some(source),
            SceneError::Parse { source, .. } => Some(source),
        }
    }
}

/// Read and parse a scene from a JSON file.
pub fn load_scene(path: impl AsRef<Path>) -> Result<Scene, SceneError> {
    let path = path.as_ref();

    let contents = fs::read_to_string(path).map_err(|source| SceneError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    let scene = serde_json::from_str(&contents).map_err(|source| SceneError::Parse {
        path: path.to_path_buf(),
        source,
    })?;

    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_the_bundled_sample_scene() {
        let scene = load_scene("scenes/simple.json").expect("sample scene should load");
        assert_eq!(scene.image.width, 400);
        assert_eq!(scene.image.height, 300);
        assert_eq!(scene.objects.len(), 3);
        assert_eq!(scene.lights.len(), 1);
    }
}
