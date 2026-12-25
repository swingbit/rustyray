//! Camera basis and primary-ray generation.

use crate::math::{Ray, Vec3};
use crate::scene::Camera;

/// An orthonormal camera frame plus the half-extents of the image plane.
pub struct CameraBasis {
    origin: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    half_width: f64,
    half_height: f64,
}

impl CameraBasis {
    /// Build the camera frame from the scene's camera settings.
    pub fn new(camera: &Camera, width: u32, height: u32) -> Self {
        let origin = camera.position();
        let forward = (camera.look_at() - origin).normalized();
        let right = forward.cross(camera.up()).normalized();
        let up = right.cross(forward);

        let aspect = width as f64 / height as f64;
        let half_height = (camera.fov_degrees.to_radians() / 2.0).tan();
        let half_width = half_height * aspect;

        Self {
            origin,
            forward,
            right,
            up,
            half_width,
            half_height,
        }
    }

    /// Build the primary ray through the center of pixel `(x, y)`.
    pub fn ray_for_pixel(&self, x: u32, y: u32, width: u32, height: u32) -> Ray {
        self.ray_for_sample(x, y, width, height, 0.5, 0.5)
    }

    /// Build the primary ray through sub-pixel position `(sx, sy)` in `[0, 1)`.
    pub fn ray_for_sample(
        &self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        sx: f64,
        sy: f64,
    ) -> Ray {
        // Map the sub-pixel position to normalized device coordinates in [-1, 1].
        let u = (x as f64 + sx) / width as f64 * 2.0 - 1.0;
        let v = 1.0 - (y as f64 + sy) / height as f64 * 2.0;

        let direction = (self.forward
            + self.right * (u * self.half_width)
            + self.up * (v * self.half_height))
        .normalized();
        Ray::new(self.origin, direction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Camera;

    #[test]
    fn center_pixel_ray_points_forward() {
        let camera = Camera {
            position: [0.0, 0.0, 0.0],
            look_at: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
            fov_degrees: 60.0,
        };
        let basis = CameraBasis::new(&camera, 1, 1);
        let ray = basis.ray_for_pixel(0, 0, 1, 1);
        assert!((ray.direction.z + 1.0).abs() < 1e-9);
        assert!(ray.direction.x.abs() < 1e-9);
        assert!(ray.direction.y.abs() < 1e-9);
    }

    #[test]
    fn sample_offsets_change_the_ray() {
        let camera = Camera {
            position: [0.0, 0.0, 0.0],
            look_at: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
            fov_degrees: 60.0,
        };
        let basis = CameraBasis::new(&camera, 1, 1);
        let center = basis.ray_for_pixel(0, 0, 1, 1);
        let corner = basis.ray_for_sample(0, 0, 1, 1, 0.0, 0.0);
        assert!((center.direction.x - corner.direction.x).abs() > 1e-6);
        assert!((center.direction.y - corner.direction.y).abs() > 1e-6);
    }
}
