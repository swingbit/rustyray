//! Turning a [`Scene`] into an image.

use crate::camera::CameraBasis;
use crate::color::{color_blend, Color};
use crate::image::Image;
use crate::intersect::closest_hit;
use crate::math::Ray;
use crate::options::{Feature, RenderOptions};
use crate::rng::Rng;
use crate::scene::Scene;
use crate::shading::shade;

/// Maximum recursion depth for reflected rays.
const MAX_DEPTH: u32 = 5;

/// Render the scene, supersampling each pixel when anti-aliasing is enabled.
pub fn render(scene: &Scene, options: &RenderOptions) -> Image {
    let width = scene.image.width;
    let height = scene.image.height;
    let mut image = Image::new(width, height);
    let camera = CameraBasis::new(&scene.camera, width, height);
    let anti_aliasing = options.has(Feature::AntiAliasing) && options.aa_samples() > 1;

    for y in 0..height {
        for x in 0..width {
            let mut rng = Rng::new(pixel_seed(x, y));
            let color = if anti_aliasing {
                sample_pixel(scene, &camera, options, &mut rng, x, y, width, height)
            } else {
                let ray = camera.ray_for_pixel(x, y, width, height);
                trace(scene, &ray, options, &mut rng, MAX_DEPTH)
            };
            image.set(x, y, color, options.has(Feature::Gamma));
        }
    }

    image
}

/// Average `options.aa_samples()` jittered samples over pixel `(x, y)`.
///
/// Samples are stratified on a `ceil(sqrt(samples))` grid, one random point
/// per stratum, and averaged in linear space.
fn sample_pixel(
    scene: &Scene,
    camera: &CameraBasis,
    options: &RenderOptions,
    rng: &mut Rng,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Color {
    let samples = options.aa_samples();
    let grid = (samples as f64).sqrt().ceil() as u32;
    let mut sum = [0.0; 3];

    for i in 0..samples {
        let sx = i % grid;
        let sy = i / grid;
        let jx = (sx as f64 + rng.next_f64()) / grid as f64;
        let jy = (sy as f64 + rng.next_f64()) / grid as f64;
        let ray = camera.ray_for_sample(x, y, width, height, jx, jy);
        let color = trace(scene, &ray, options, rng, MAX_DEPTH);
        sum[0] += color[0];
        sum[1] += color[1];
        sum[2] += color[2];
    }

    let inv = 1.0 / samples as f64;
    [sum[0] * inv, sum[1] * inv, sum[2] * inv]
}

fn pixel_seed(x: u32, y: u32) -> u64 {
    ((x as u64) << 32) ^ (y as u64) ^ 0x9E37_79B9_7F4A_7C15
}

/// Find the color seen along a single ray.
fn trace(
    scene: &Scene,
    ray: &Ray,
    options: &RenderOptions,
    rng: &mut Rng,
    depth: u32,
) -> Color {
    let hit = match closest_hit(scene, ray) {
        Some(hit) => hit,
        None => return scene.background,
    };

    let local = shade(scene, &hit, ray, options, rng);

    if !options.has(Feature::Reflections) || hit.material.reflectivity <= 0.0 || depth == 0 {
        return local;
    }

    let reflectivity = hit.material.reflectivity.clamp(0.0, 1.0);
    let reflected_dir = ray.direction.reflect(hit.normal);
    let reflected_ray = Ray::new(hit.point + hit.normal * 1e-4, reflected_dir);
    let reflected = trace(scene, &reflected_ray, options, rng, depth - 1);

    color_blend(local, reflected, reflectivity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Material;
    use crate::math::Vec3;
    use crate::scene::{Object, Sphere};
    use crate::test_util::test_scene;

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
    fn quality_zero_returns_flat_color() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let scene = test_scene(vec![sphere], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = trace(&scene, &ray, &RenderOptions::from_quality(0), &mut rng, MAX_DEPTH);
        assert_eq!(color, [1.0, 0.0, 0.0]);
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
        let mut options = RenderOptions::default();
        options.disable(Feature::Reflections);

        let mut rng = Rng::new(1);
        let color = trace(&scene, &ray, &options, &mut rng, MAX_DEPTH);
        // Without reflections, only the ambient albedo remains.
        assert!((color[0] - 0.05).abs() < 1e-9);
    }

    #[test]
    fn anti_aliasing_blends_pixel_edges() {
        let sphere = Object::Sphere(Sphere {
            center: [0.43, 0.0, -6.0],
            radius: 0.6,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let scene = test_scene(vec![sphere], vec![]);

        let mut off = RenderOptions::default();
        off.disable(Feature::AntiAliasing);
        off.disable(Feature::Gamma);
        let image_off = render(&scene, &off);

        let mut on = RenderOptions::default();
        on.disable(Feature::Gamma);
        on.set_aa_samples(4);
        let image_on = render(&scene, &on);

        assert_ne!(image_off.pixels[0], image_on.pixels[0]);
    }
}
