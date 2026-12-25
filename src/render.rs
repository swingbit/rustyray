//! Turning a [`Scene`] into an image.
//!
//! This is a simple renderer: it shoots one primary ray per pixel, finds the
//! closest object it hits, and shades it with Lambertian diffuse and
//! Blinn-Phong specular lighting, shadows, and recursive reflections.

use std::fmt;

use crate::math::{Ray, Vec3};
use crate::scene::{Light, Material, Object, Plane, Scene, Sphere};

/// A simple RGB image buffer.
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Row-major pixels, each as `[r, g, b]` in the range `0..=255`.
    pub pixels: Vec<[u8; 3]>,
}

impl Image {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0, 0, 0]; (width * height) as usize],
        }
    }

    /// Store a linear color (each channel in `0.0..=1.0`) at pixel `(x, y)`.
    pub fn set(&mut self, x: u32, y: u32, color: [f64; 3]) {
        let index = (y * self.width + x) as usize;
        self.pixels[index] = [
            to_byte(color[0]),
            to_byte(color[1]),
            to_byte(color[2]),
        ];
    }

    /// Encode the image as a binary PPM (P6) file.
    pub fn to_ppm(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 3 + 32);
        out.extend_from_slice(format!("P6\n{} {}\n255\n", self.width, self.height).as_bytes());
        for pixel in &self.pixels {
            out.extend_from_slice(pixel);
        }
        out
    }
}

fn to_byte(channel: f64) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Number of shadow-ray samples used per light for soft shadows.
const SOFT_SHADOW_SAMPLES: u32 = 32;

/// Maximum recursion depth for reflected rays.
const MAX_DEPTH: u32 = 5;

/// Small deterministic PRNG (xorshift64*) used for area-light sampling.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 1 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A uniformly distributed unit vector.
fn random_unit_vector(rng: &mut Rng) -> Vec3 {
    let z = 2.0 * rng.next_f64() - 1.0;
    let phi = 2.0 * std::f64::consts::PI * rng.next_f64();
    let r = (1.0 - z * z).sqrt();
    Vec3::new(r * phi.cos(), r * phi.sin(), z)
}

/// Which rendering features to enable.
///
/// The default enables every feature (best quality). Individual features can
/// be turned off, or a cumulative quality level can be selected with
/// [`RenderOptions::from_quality`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderOptions {
    /// Apply Lambertian diffuse lighting and Blinn-Phong specular highlights.
    pub diffuse: bool,
    /// Cast shadow rays toward each light.
    pub shadows: bool,
    /// Sample area lights for soft shadows. Only applies when `shadows` is on.
    pub soft_shadows: bool,
    /// Trace reflected rays. Reserved for when reflections are implemented.
    pub reflections: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            diffuse: true,
            shadows: true,
            soft_shadows: true,
            reflections: true,
        }
    }
}

impl RenderOptions {
    /// Build options from a cumulative quality level.
    ///
    /// - `0`: flat surface color only
    /// - `1`: + diffuse shading
    /// - `2`: + shadows
    /// - `3`: + soft shadows
    /// - `4`: + reflections
    pub fn from_quality(level: u8) -> Self {
        Self {
            diffuse: level >= 1,
            shadows: level >= 2,
            soft_shadows: level >= 3,
            reflections: level >= 4,
        }
    }
}

impl fmt::Display for RenderOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "diffuse={}, shadows={}, soft_shadows={}, reflections={}",
            self.diffuse, self.shadows, self.soft_shadows, self.reflections
        )
    }
}

/// Render the scene by tracing one primary ray per pixel.
pub fn render(scene: &Scene, options: &RenderOptions) -> Image {
    let width = scene.image.width;
    let height = scene.image.height;
    let mut image = Image::new(width, height);

    // Build an orthonormal camera basis from the scene's camera settings.
    let origin = scene.camera.position();
    let forward = (scene.camera.look_at() - origin).normalized();
    let right = forward.cross(scene.camera.up()).normalized();
    let up = right.cross(forward);

    let aspect = width as f64 / height as f64;
    let half_height = (scene.camera.fov_degrees.to_radians() / 2.0).tan();
    let half_width = half_height * aspect;

    for y in 0..height {
        for x in 0..width {
            // Map pixel center to normalized device coordinates in [-1, 1].
            let u = (x as f64 + 0.5) / width as f64 * 2.0 - 1.0;
            let v = 1.0 - (y as f64 + 0.5) / height as f64 * 2.0;

            let direction =
                (forward + right * (u * half_width) + up * (v * half_height)).normalized();
            let ray = Ray::new(origin, direction);

            let mut rng = Rng::new(((x as u64) << 32) ^ (y as u64) ^ 0x9E37_79B9_7F4A_7C15);
            image.set(x, y, trace(scene, &ray, options, &mut rng, MAX_DEPTH));
        }
    }

    image
}

/// The nearest surface a ray hit.
struct Hit {
    /// Distance along the ray to the hit point.
    t: f64,
    /// World-space point where the ray met the surface.
    point: Vec3,
    /// Unit surface normal at the hit point.
    normal: Vec3,
    /// Surface material of the object that was hit.
    material: Material,
}

/// Find the nearest object hit by `ray`, if any.
fn closest_hit(scene: &Scene, ray: &Ray) -> Option<Hit> {
    let mut closest: Option<Hit> = None;

    for object in &scene.objects {
        match object {
            Object::Sphere(sphere) => {
                if let Some(t) = intersect_sphere(ray, sphere) {
                    if closest.as_ref().map_or(true, |hit| t < hit.t) {
                        let point = ray.at(t);
                        let normal = (point - sphere.center()).normalized();
                        closest = Some(Hit {
                            t,
                            point,
                            normal,
                            material: sphere.material,
                        });
                    }
                }
            },
            Object::Plane(plane) => {
                if let Some(t) = intersect_plane(ray, plane) {
                    if closest.as_ref().map_or(true, |hit| t < hit.t) {
                        let point = ray.at(t);
                        let normal = plane.normal().normalized();
                        closest = Some(Hit { t, point, normal, material: plane.material });
                    }
                }
            }
        }
    }

    closest
}

/// Find the color seen along a single ray.
fn trace(
    scene: &Scene,
    ray: &Ray,
    options: &RenderOptions,
    rng: &mut Rng,
    depth: u32,
) -> [f64; 3] {
    match closest_hit(scene, ray) {
        Some(hit) => {
            let local = shade(scene, &hit, ray, options, rng);

            if options.reflections && hit.material.reflectivity > 0.0 && depth > 0 {
                let reflectivity = hit.material.reflectivity.clamp(0.0, 1.0);
                let reflected_dir =
                    ray.direction - hit.normal * (2.0 * ray.direction.dot(hit.normal));
                let reflected_ray = Ray::new(hit.point + hit.normal * 1e-4, reflected_dir);
                let reflected = trace(scene, &reflected_ray, options, rng, depth - 1);

                [
                    local[0] * (1.0 - reflectivity) + reflected[0] * reflectivity,
                    local[1] * (1.0 - reflectivity) + reflected[1] * reflectivity,
                    local[2] * (1.0 - reflectivity) + reflected[2] * reflectivity,
                ]
            } else {
                local
            }
        }
        None => scene.background,
    }
}

/// Fraction of a surface's color that is always visible, even when unlit.
const AMBIENT: f64 = 0.05;

/// Fraction of `light` visible from `hit` (1.0 = fully lit, 0.0 = fully shadowed).
fn light_visibility(
    scene: &Scene,
    hit: &Hit,
    light: &Light,
    dir: Vec3,
    distance: f64,
    options: &RenderOptions,
    rng: &mut Rng,
) -> f64 {
    if !options.shadows {
        return 1.0;
    }

    if options.soft_shadows && light.radius > 0.0 {
        let mut visible = 0.0;
        for _ in 0..SOFT_SHADOW_SAMPLES {
            let sample = light.position() + random_unit_vector(rng) * light.radius;
            let to_sample = sample - hit.point;
            let sample_distance = to_sample.length();
            let sample_dir = to_sample * (1.0 / sample_distance);
            let shadow_ray = Ray::new(hit.point + hit.normal * 1e-4, sample_dir);
            let blocked = match closest_hit(scene, &shadow_ray) {
                Some(blocker) if blocker.t < sample_distance => true,
                _ => false,
            };
            if !blocked {
                visible += 1.0;
            }
        }
        visible / SOFT_SHADOW_SAMPLES as f64
    } else {
        let shadow_ray = Ray::new(hit.point + hit.normal * 1e-4, dir);
        match closest_hit(scene, &shadow_ray) {
            Some(blocker) if blocker.t < distance => 0.0,
            _ => 1.0,
        }
    }
}

/// Shade a surface point using Lambertian diffuse and Blinn-Phong specular
/// lighting from every light.
fn shade(
    scene: &Scene,
    hit: &Hit,
    ray: &Ray,
    options: &RenderOptions,
    rng: &mut Rng,
) -> [f64; 3] {
    // Fast path: no lighting and no shadows means the flat surface color.
    if !options.diffuse && !options.shadows {
        return hit.material.albedo;
    }

    let view = ray.direction * -1.0;

    let mut color = if options.diffuse {
        [
            hit.material.albedo[0] * AMBIENT,
            hit.material.albedo[1] * AMBIENT,
            hit.material.albedo[2] * AMBIENT,
        ]
    } else {
        [0.0, 0.0, 0.0]
    };

    let mut visible_sum = 0.0;
    let mut total_lights = 0usize;

    for light in &scene.lights {
        total_lights += 1;

        let to_light = light.position() - hit.point;
        let distance = to_light.length();
        let dir = to_light * (1.0 / distance);

        let visibility = light_visibility(scene, hit, light, dir, distance, options, rng);
        visible_sum += visibility;

        if options.diffuse {
            let cos = hit.normal.dot(dir).max(0.0);
            let k = light.intensity * cos * visibility;
            for i in 0..3 {
                color[i] += hit.material.albedo[i] * light.color[i] * k;
            }

            // Blinn-Phong specular highlight, only when the light is in front.
            if cos > 0.0 {
                let half = (dir + view).normalized();
                let spec = hit.normal.dot(half).max(0.0).powf(hit.material.shininess);
                let spec_k = light.intensity * spec * visibility;
                for i in 0..3 {
                    color[i] += hit.material.specular[i] * light.color[i] * spec_k;
                }
            }
        }
    }

    if options.diffuse {
        color
    } else {
        // Flat color, darkened when lights are blocked.
        let visibility = if total_lights == 0 {
            1.0
        } else {
            visible_sum / total_lights as f64
        };
        let factor = AMBIENT + (1.0 - AMBIENT) * visibility;
        [
            hit.material.albedo[0] * factor,
            hit.material.albedo[1] * factor,
            hit.material.albedo[2] * factor,
        ]
    }
}

/// Return the distance `t > 0` at which `ray` hits `sphere`, if it does.
fn intersect_sphere(ray: &Ray, sphere: &Sphere) -> Option<f64> {
    let oc = ray.origin - sphere.center();
    let a = ray.direction.dot(ray.direction);
    let b = 2.0 * oc.dot(ray.direction);
    let c = oc.dot(oc) - sphere.radius * sphere.radius;

    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return None;
    }

    let sqrt_d = discriminant.sqrt();
    let t1 = (-b - sqrt_d) / (2.0 * a);
    let t2 = (-b + sqrt_d) / (2.0 * a);

    if t1 > 0.0 {
        Some(t1)
    } else if t2 > 0.0 {
        Some(t2)
    } else {
        None
    }
}

fn intersect_plane(ray: &Ray, plane: &Plane) -> Option<f64> {
    let normal = plane.normal().normalized();
    let denom = normal.dot(ray.direction);
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = (plane.point() - ray.origin).dot(normal) / denom;
    if t > 0.0 { Some(t) } else { None }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scene::{Camera, ImageSettings, Light};

    #[test]
    fn ray_hits_sphere_in_front_of_it() {
        let sphere = Sphere {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let t = intersect_sphere(&ray, &sphere).expect("ray should hit the sphere");
        assert!((t - 4.0).abs() < 1e-9);
    }

    #[test]
    fn ray_misses_sphere() {
        let sphere = Sphere {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 1.0, 0.0));
        assert!(intersect_sphere(&ray, &sphere).is_none());
    }

    fn test_scene(objects: Vec<Object>, lights: Vec<Light>) -> Scene {
        Scene {
            camera: Camera {
                position: [0.0, 0.0, 0.0],
                look_at: [0.0, 0.0, -1.0],
                up: [0.0, 1.0, 0.0],
                fov_degrees: 60.0,
            },
            image: ImageSettings {
                width: 1,
                height: 1,
            },
            background: [0.1, 0.2, 0.3],
            objects,
            lights,
        }
    }

    #[test]
    fn closest_hit_picks_nearest_sphere() {
        let near = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let far = Object::Sphere(Sphere {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            material: Material::matte([0.0, 1.0, 0.0]),
        });
        let scene = test_scene(vec![far, near], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let hit = closest_hit(&scene, &ray).expect("ray should hit a sphere");
        assert!((hit.t - 2.0).abs() < 1e-9);
        assert_eq!(hit.material.albedo, [1.0, 0.0, 0.0]);
        assert!((hit.point.z + 2.0).abs() < 1e-9);
        assert!((hit.normal.z - 1.0).abs() < 1e-9);
    }

    #[test]
    fn trace_returns_background_on_miss() {
        let scene = test_scene(vec![], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let mut rng = Rng::new(1);
        assert_eq!(
            trace(&scene, &ray, &RenderOptions::default(), &mut rng, MAX_DEPTH),
            [0.1, 0.2, 0.3]
        );
    }

    #[test]
    fn shade_uses_lambert_cosine() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let light = Light {
            position: [0.0, 0.0, 0.0],
            color: [1.0, 1.0, 1.0],
            intensity: 0.5,
            radius: 0.0,
        };
        let scene = test_scene(vec![sphere], vec![light]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = trace(&scene, &ray, &RenderOptions::default(), &mut rng, MAX_DEPTH);
        // Ambient 0.05 + diffuse 0.5 * cos(0) = 0.55 on the red channel.
        assert!((color[0] - 0.55).abs() < 1e-9);
        assert!(color[1].abs() < 1e-9);
        assert!(color[2].abs() < 1e-9);
    }

    #[test]
    fn light_behind_surface_contributes_nothing() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let light = Light {
            position: [0.0, 0.0, -10.0],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            radius: 0.0,
        };
        let scene = test_scene(vec![sphere], vec![light]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = trace(&scene, &ray, &RenderOptions::default(), &mut rng, MAX_DEPTH);
        // The light is behind the surface, so only ambient remains.
        assert!((color[0] - 0.05).abs() < 1e-9);
    }

    #[test]
    fn shadow_blocks_light() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let plane = Object::Plane(Plane {
            point: [0.0, -1.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            material: Material::matte([0.5, 0.5, 0.5]),
        });
        let light = Light {
            position: [0.0, 5.0, 0.0],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            radius: 0.0,
        };
        let scene = test_scene(vec![sphere, plane], vec![light]);
        let hit = Hit {
            t: 0.0,
            point: Vec3::new(0.0, -1.0, -3.6),
            normal: Vec3::new(0.0, 1.0, 0.0),
            material: Material::matte([0.5, 0.5, 0.5]),
        };

        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let mut rng = Rng::new(1);
        let color = shade(&scene, &hit, &ray, &RenderOptions::default(), &mut rng);
        // The sphere blocks the light, so only ambient remains.
        assert!((color[0] - 0.025).abs() < 1e-9);
    }

    #[test]
    fn quality_zero_returns_flat_color() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let light = Light {
            position: [0.0, 0.0, 0.0],
            color: [1.0, 1.0, 1.0],
            intensity: 0.5,
            radius: 0.0,
        };
        let scene = test_scene(vec![sphere], vec![light]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = trace(&scene, &ray, &RenderOptions::from_quality(0), &mut rng, MAX_DEPTH);
        assert_eq!(color, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn quality_one_disables_shadows() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let plane = Object::Plane(Plane {
            point: [0.0, -1.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            material: Material::matte([0.5, 0.5, 0.5]),
        });
        let light = Light {
            position: [0.0, 5.0, 0.0],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            radius: 0.0,
        };
        let scene = test_scene(vec![sphere, plane], vec![light]);
        let hit = Hit {
            t: 0.0,
            point: Vec3::new(0.0, -1.0, -3.6),
            normal: Vec3::new(0.0, 1.0, 0.0),
            material: Material::matte([0.5, 0.5, 0.5]),
        };

        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let mut rng = Rng::new(1);
        let color = shade(&scene, &hit, &ray, &RenderOptions::from_quality(1), &mut rng);
        // Shadows are off, so the light contributes even though the sphere blocks it.
        assert!(color[0] > 0.025);
    }

    #[test]
    fn shadows_apply_without_diffuse() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let plane = Object::Plane(Plane {
            point: [0.0, -1.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            material: Material::matte([0.5, 0.5, 0.5]),
        });
        let light = Light {
            position: [0.0, 5.0, 0.0],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            radius: 0.0,
        };
        let scene = test_scene(vec![sphere, plane], vec![light]);
        let options = RenderOptions {
            diffuse: false,
            shadows: true,
            soft_shadows: false,
            reflections: false,
        };

        // Point on the plane directly under the sphere: shadowed.
        let shadowed = Hit {
            t: 0.0,
            point: Vec3::new(0.0, -1.0, -3.6),
            normal: Vec3::new(0.0, 1.0, 0.0),
            material: Material::matte([0.5, 0.5, 0.5]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let mut rng = Rng::new(1);
        let color = shade(&scene, &shadowed, &ray, &options, &mut rng);
        assert!((color[0] - 0.025).abs() < 1e-9);

        // Point on the plane far from the sphere: lit.
        let lit = Hit {
            t: 0.0,
            point: Vec3::new(3.0, -1.0, -3.0),
            normal: Vec3::new(0.0, 1.0, 0.0),
            material: Material::matte([0.5, 0.5, 0.5]),
        };
        let color = shade(&scene, &lit, &ray, &options, &mut rng);
        assert!((color[0] - 0.5).abs() < 1e-9);
    }

    #[test]
    fn quality_three_enables_soft_shadows() {
        let options = RenderOptions::from_quality(3);
        assert!(options.diffuse);
        assert!(options.shadows);
        assert!(options.soft_shadows);
        assert!(!options.reflections);
    }

    #[test]
    fn soft_shadows_produce_partial_visibility() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, 0.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let plane = Object::Plane(Plane {
            point: [0.0, -1.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            material: Material::matte([1.0, 1.0, 1.0]),
        });
        let light = Light {
            position: [0.0, 10.0, 0.0],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            radius: 5.0,
        };
        let scene = test_scene(vec![sphere, plane], vec![light]);
        let options = RenderOptions {
            diffuse: false,
            shadows: true,
            soft_shadows: true,
            reflections: false,
        };
        let hit = Hit {
            t: 0.0,
            point: Vec3::new(1.1, -1.0, 0.0),
            normal: Vec3::new(0.0, 1.0, 0.0),
            material: Material::matte([1.0, 1.0, 1.0]),
        };

        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let mut rng = Rng::new(1);
        let color = shade(&scene, &hit, &ray, &options, &mut rng);
        // Partially shadowed: between ambient-only and fully lit.
        assert!(color[0] > AMBIENT && color[0] < 1.0);
    }

    #[test]
    fn glossy_material_adds_specular_highlight() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::glossy([0.0, 0.0, 0.0], 10.0),
        });
        let light = Light {
            position: [0.0, 0.0, 0.0],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            radius: 0.0,
        };
        let scene = test_scene(vec![sphere], vec![light]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = trace(&scene, &ray, &RenderOptions::default(), &mut rng, MAX_DEPTH);
        // Albedo is black, so only the specular highlight contributes.
        assert!((color[0] - 1.0).abs() < 1e-9);
        assert!((color[1] - 1.0).abs() < 1e-9);
        assert!((color[2] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn mirror_material_reflects_the_background() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::mirror([1.0, 0.0, 0.0]),
        });
        let scene = test_scene(vec![sphere], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = trace(&scene, &ray, &RenderOptions::default(), &mut rng, MAX_DEPTH);
        // The reflected ray goes back toward the camera and misses everything,
        // so the mirror shows the background.
        assert_eq!(color, [0.1, 0.2, 0.3]);
    }

    #[test]
    fn reflections_can_be_disabled() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::mirror([1.0, 0.0, 0.0]),
        });
        let scene = test_scene(vec![sphere], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let options = RenderOptions {
            reflections: false,
            ..RenderOptions::default()
        };

        let mut rng = Rng::new(1);
        let color = trace(&scene, &ray, &options, &mut rng, MAX_DEPTH);
        // Without reflections, only the ambient albedo remains.
        assert!((color[0] - 0.05).abs() < 1e-9);
    }
}
