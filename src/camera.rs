//! Camera basis and primary-ray generation.

use crate::math::{Ray, Vec3};
use crate::rng::Rng;
use crate::scene::Camera;

/// An orthonormal camera frame plus the half-extents of the image plane.
pub struct CameraBasis {
    origin: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    half_width: f64,
    half_height: f64,
    aperture: f64,
    focus_distance: f64,
    depth_of_field: bool,
}

impl CameraBasis {
    /// Build the camera frame from the scene's camera settings.
    pub fn new(camera: &Camera, width: u32, height: u32) -> Self {
        let origin = camera.position();
        let look_at = camera.look_at();
        let forward = (look_at - origin).normalized();
        let right = forward.cross(camera.up()).normalized();
        let up = right.cross(forward);

        let aspect = width as f64 / height as f64;
        let half_height = (camera.fov_degrees.to_radians() / 2.0).tan();
        let half_width = half_height * aspect;

        let aperture = camera.aperture.max(0.0);
        let focus_distance = if camera.focus_distance > 0.0 {
            camera.focus_distance
        } else {
            (look_at - origin).length()
        };

        Self {
            origin,
            forward,
            right,
            up,
            half_width,
            half_height,
            aperture,
            focus_distance,
            depth_of_field: true,
        }
    }

    /// Enable or disable depth of field for this camera.
    pub fn with_depth_of_field(mut self, enabled: bool) -> Self {
        self.depth_of_field = enabled;
        self
    }

    /// Whether this camera has a finite aperture and depth of field enabled.
    pub fn has_depth_of_field(&self) -> bool {
        self.depth_of_field && self.aperture > 0.0 && self.focus_distance > 0.0
    }

    /// Build the primary ray through the center of pixel `(x, y)`.
    pub fn ray_for_pixel(&self, x: u32, y: u32, width: u32, height: u32, rng: &mut Rng) -> Ray {
        let lens = if self.has_depth_of_field() {
            (rng.next_f64(), rng.next_f64())
        } else {
            (0.5, 0.5)
        };
        self.ray_for_sample(x, y, width, height, (0.5, 0.5), lens)
    }

    /// Build the primary ray through sub-pixel position `sample` in `[0, 1)`
    /// and lens position `lens` in `[0, 1)`.
    pub fn ray_for_sample(
        &self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        sample: (f64, f64),
        lens: (f64, f64),
    ) -> Ray {
        // Map the sub-pixel position to normalized device coordinates in [-1, 1].
        let (sx, sy) = sample;
        let u = (x as f64 + sx) / width as f64 * 2.0 - 1.0;
        let v = 1.0 - (y as f64 + sy) / height as f64 * 2.0;

        let direction =
            (self.forward + self.right * (u * self.half_width) + self.up * (v * self.half_height))
                .normalized();

        if !self.has_depth_of_field() {
            return Ray::new(self.origin, direction);
        }

        // Intersect the pinhole ray with the focal plane, then aim from a
        // point on the lens toward that focus point.
        let cos_forward = direction.dot(self.forward);
        if cos_forward <= 0.0 {
            return Ray::new(self.origin, direction);
        }
        let focus_t = self.focus_distance / cos_forward;
        let focus_point = self.origin + direction * focus_t;
        let lens_origin = self.origin + self.sample_lens(lens);
        Ray::new(lens_origin, (focus_point - lens_origin).normalized())
    }

    /// A point on the camera's lens disk, relative to the origin.
    fn sample_lens(&self, lens: (f64, f64)) -> Vec3 {
        let (x, y) = concentric_disk(lens.0, lens.1);
        self.right * (x * self.aperture) + self.up * (y * self.aperture)
    }
}

/// Map a point in `[0, 1)^2` to the unit disk using concentric mapping.
fn concentric_disk(u1: f64, u2: f64) -> (f64, f64) {
    let a = 2.0 * u1 - 1.0;
    let b = 2.0 * u2 - 1.0;
    if a == 0.0 && b == 0.0 {
        return (0.0, 0.0);
    }
    let (r, theta) = if a.abs() > b.abs() {
        (a, std::f64::consts::FRAC_PI_4 * (b / a))
    } else {
        (
            b,
            std::f64::consts::FRAC_PI_2 - std::f64::consts::FRAC_PI_4 * (a / b),
        )
    };
    (r * theta.cos(), r * theta.sin())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Camera;

    fn test_camera(aperture: f64, focus_distance: f64) -> Camera {
        Camera {
            position: [0.0, 0.0, 0.0],
            look_at: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
            fov_degrees: 60.0,
            aperture,
            focus_distance,
        }
    }

    #[test]
    fn center_pixel_ray_points_forward() {
        let camera = test_camera(0.0, 0.0);
        let basis = CameraBasis::new(&camera, 1, 1);
        let mut rng = Rng::new(1);
        let ray = basis.ray_for_pixel(0, 0, 1, 1, &mut rng);
        assert!((ray.direction.z + 1.0).abs() < 1e-9);
        assert!(ray.direction.x.abs() < 1e-9);
        assert!(ray.direction.y.abs() < 1e-9);
    }

    #[test]
    fn sample_offsets_change_the_ray() {
        let camera = test_camera(0.0, 0.0);
        let basis = CameraBasis::new(&camera, 1, 1);
        let mut rng = Rng::new(1);
        let center = basis.ray_for_pixel(0, 0, 1, 1, &mut rng);
        let corner = basis.ray_for_sample(0, 0, 1, 1, (0.0, 0.0), (0.5, 0.5));
        assert!((center.direction.x - corner.direction.x).abs() > 1e-6);
        assert!((center.direction.y - corner.direction.y).abs() > 1e-6);
    }

    #[test]
    fn pinhole_camera_keeps_origin() {
        let camera = test_camera(0.0, 0.0);
        let basis = CameraBasis::new(&camera, 1, 1);
        let mut rng = Rng::new(1);
        let ray = basis.ray_for_pixel(0, 0, 1, 1, &mut rng);
        assert!((ray.origin - Vec3::zero()).length() < 1e-9);
    }

    #[test]
    fn aperture_samples_points_on_the_lens() {
        let camera = test_camera(0.5, 0.0);
        let basis = CameraBasis::new(&camera, 1, 1);
        let mut rng = Rng::new(1);
        for _ in 0..20 {
            let ray = basis.ray_for_pixel(0, 0, 1, 1, &mut rng);
            let offset = ray.origin - Vec3::zero();
            assert!(offset.length() <= 0.5 + 1e-9);
            assert!(offset.length() > 0.0);
        }
    }

    #[test]
    fn depth_of_field_rays_converge_on_the_focus_plane() {
        let camera = test_camera(0.5, 2.0);
        let forward = (camera.look_at() - camera.position()).normalized();
        let pinhole = CameraBasis::new(&test_camera(0.0, 2.0), 1, 1);
        let pinhole_ray = pinhole.ray_for_sample(0, 0, 1, 1, (0.5, 0.5), (0.5, 0.5));
        let focus_t = 2.0 / pinhole_ray.direction.dot(forward);
        let focus_point = pinhole_ray.origin + pinhole_ray.direction * focus_t;

        let basis = CameraBasis::new(&camera, 1, 1);
        for lens in [(0.1, 0.2), (0.8, 0.3), (0.4, 0.9), (0.7, 0.7)] {
            let ray = basis.ray_for_sample(0, 0, 1, 1, (0.5, 0.5), lens);
            let t = (focus_point - ray.origin).dot(forward) / ray.direction.dot(forward);
            assert!((ray.at(t) - focus_point).length() < 1e-9);
        }
    }

    #[test]
    fn depth_of_field_is_active_only_with_aperture() {
        let pinhole = CameraBasis::new(&test_camera(0.0, 0.0), 1, 1);
        assert!(!pinhole.has_depth_of_field());
        let dof = CameraBasis::new(&test_camera(0.5, 0.0), 1, 1);
        assert!(dof.has_depth_of_field());
    }

    #[test]
    fn depth_of_field_can_be_disabled() {
        let camera = test_camera(0.5, 0.0);
        let basis = CameraBasis::new(&camera, 1, 1).with_depth_of_field(false);
        assert!(!basis.has_depth_of_field());
        let mut rng = Rng::new(1);
        let ray = basis.ray_for_pixel(0, 0, 1, 1, &mut rng);
        assert!((ray.origin - Vec3::zero()).length() < 1e-9);
    }

    #[test]
    fn concentric_disk_stays_inside_unit_disk() {
        for i in 0..10 {
            for j in 0..10 {
                let (x, y) = concentric_disk(i as f64 / 10.0, j as f64 / 10.0);
                assert!(x * x + y * y <= 1.0 + 1e-9);
            }
        }
    }

    #[test]
    fn default_focus_distance_focuses_on_look_at() {
        let camera = test_camera(0.5, 0.0);
        let basis = CameraBasis::new(&camera, 1, 1);
        let mut rng = Rng::new(1);
        let ray = basis.ray_for_pixel(0, 0, 1, 1, &mut rng);
        let t = (camera.look_at() - ray.origin).length();
        assert!((ray.at(t) - camera.look_at()).length() < 1e-9);
    }
}
