//! Shared helpers for unit tests.

use crate::scene::{Camera, ImageSettings, Light, Object, Scene};

/// Build a small 1×1 scene with a default camera and background.
pub fn test_scene(objects: Vec<Object>, lights: Vec<Light>) -> Scene {
    Scene {
        camera: Camera {
            position: [0.0, 0.0, 0.0],
            look_at: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
            fov_degrees: 60.0,
            aperture: 0.0,
            focus_distance: 0.0,
        },
        image: ImageSettings {
            width: 1,
            height: 1,
        },
        background: [0.1, 0.2, 0.3],
        definitions: Default::default(),
        objects,
        generators: Vec::new(),
        lights,
    }
}
