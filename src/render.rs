//! Turning a [`Scene`] into an image.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use rayon::prelude::*;

use crate::bvh::{closest_hit, Bvh};
use crate::camera::CameraBasis;
use crate::color::{color_blend, color_mul, Color};
use crate::image::{to_pixel, Image};
use crate::intersect::Hit;
use crate::math::{Ray, Vec3};
use crate::options::{Feature, RenderOptions};
use crate::rng::Rng;
use crate::scene::Scene;
use crate::shading::shade;

/// Minimum number of samples per pixel when depth of field is active.
const DOF_SAMPLES: u32 = 16;

/// A shared flag that can stop an in-progress render.
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    /// Create a token that has not been cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Request that the render stop as soon as possible.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// Whether cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// Render the scene, supersampling each pixel when anti-aliasing is enabled.
///
/// Pixels are independent, so they are rendered in parallel with rayon.
pub fn render(scene: &Scene, options: &RenderOptions) -> Image {
    render_with_progress(scene, options, |_, _| {})
}

/// Render the scene, calling `on_pixel` as each pixel is computed.
///
/// Pixels are processed in a deterministic shuffled order so that progress is
/// spread across the image. The callback may be called concurrently from
/// multiple threads.
pub fn render_with_progress<F>(scene: &Scene, options: &RenderOptions, on_pixel: F) -> Image
where
    F: Fn(usize, [u8; 3]) + Sync,
{
    render_with_progress_cancellable(scene, options, &CancelToken::new(), on_pixel)
}

/// Render the scene, calling `on_pixel` as each pixel is computed, and stop
/// early if `cancel` is triggered.
///
/// Cancellation is checked once per pixel, so a pixel already in progress
/// finishes before the render stops. Pixels that were not rendered keep their
/// default black value in the returned image.
pub fn render_with_progress_cancellable<F>(
    scene: &Scene,
    options: &RenderOptions,
    cancel: &CancelToken,
    on_pixel: F,
) -> Image
where
    F: Fn(usize, [u8; 3]) + Sync,
{
    let width = scene.image.width;
    let height = scene.image.height;
    let camera = CameraBasis::new(&scene.camera, width, height)
        .with_depth_of_field(options.has(Feature::DepthOfField));
    let anti_aliasing = options.has(Feature::AntiAliasing) && options.aa_samples() > 1;
    let depth_of_field = camera.has_depth_of_field();
    let gamma = options.has(Feature::Gamma);
    let bvh = if options.bvh() {
        Some(Bvh::build(&scene.objects))
    } else {
        None
    };

    let order = shuffled_indices((width as usize) * (height as usize));
    let rendered: Vec<(usize, [u8; 3])> = order
        .par_iter()
        .filter_map(|&index| {
            if cancel.is_cancelled() {
                return None;
            }
            let x = (index % width as usize) as u32;
            let y = (index / width as usize) as u32;
            let mut rng = Rng::new(pixel_seed(x, y));
            let color = if anti_aliasing || depth_of_field {
                sample_pixel(scene, bvh.as_ref(), &camera, options, &mut rng, x, y)
            } else {
                let ray = camera.ray_for_pixel(x, y, width, height, &mut rng);
                trace(
                    scene,
                    bvh.as_ref(),
                    &ray,
                    options,
                    &mut rng,
                    options.max_depth(),
                )
            };
            let pixel = to_pixel(color, gamma);
            on_pixel(index, pixel);
            Some((index, pixel))
        })
        .collect();

    let mut image = Image::new(width, height);
    for (index, pixel) in rendered {
        image.pixels[index] = pixel;
    }
    image
}

/// A deterministic Fisher–Yates shuffle of `0..count`.
fn shuffled_indices(count: usize) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..count).collect();
    let mut rng = Rng::new(0x5EED_5EED_5EED_5EED);
    for i in (1..count).rev() {
        let j = (rng.next_u64() % (i as u64 + 1)) as usize;
        indices.swap(i, j);
    }
    indices
}

/// Average jittered samples over pixel `(x, y)`.
///
/// Samples are stratified on a `ceil(sqrt(samples))` grid, one random point
/// per stratum, and averaged in linear space. Depth of field uses at least
/// [`DOF_SAMPLES`] samples so out-of-focus areas are smooth.
fn sample_pixel(
    scene: &Scene,
    bvh: Option<&Bvh>,
    camera: &CameraBasis,
    options: &RenderOptions,
    rng: &mut Rng,
    x: u32,
    y: u32,
) -> Color {
    let width = scene.image.width;
    let height = scene.image.height;
    let anti_aliasing = options.has(Feature::AntiAliasing) && options.aa_samples() > 1;
    let samples = if camera.has_depth_of_field() {
        options.aa_samples().max(DOF_SAMPLES)
    } else {
        options.aa_samples()
    };
    let grid = (samples as f64).sqrt().ceil() as u32;
    let mut sum = [0.0; 3];

    for i in 0..samples {
        let sx = i % grid;
        let sy = i / grid;
        let (jx, jy) = if anti_aliasing {
            (
                (sx as f64 + rng.next_f64()) / grid as f64,
                (sy as f64 + rng.next_f64()) / grid as f64,
            )
        } else {
            (0.5, 0.5)
        };
        let lx = (sx as f64 + rng.next_f64()) / grid as f64;
        let ly = (sy as f64 + rng.next_f64()) / grid as f64;
        let ray = camera.ray_for_sample(x, y, width, height, (jx, jy), (lx, ly));
        let color = trace(scene, bvh, &ray, options, rng, options.max_depth());
        sum[0] += color[0];
        sum[1] += color[1];
        sum[2] += color[2];
    }

    let inv = 1.0 / samples as f64;
    [sum[0] * inv, sum[1] * inv, sum[2] * inv]
}

/// Deterministic per-pixel seed so renders are reproducible.
fn pixel_seed(x: u32, y: u32) -> u64 {
    ((x as u64) << 32) ^ (y as u64) ^ 0x9E37_79B9_7F4A_7C15
}

/// Find the color seen along a single ray.
fn trace(
    scene: &Scene,
    bvh: Option<&Bvh>,
    ray: &Ray,
    options: &RenderOptions,
    rng: &mut Rng,
    depth: u32,
) -> Color {
    let hit = match closest_hit(scene, bvh, ray, f64::INFINITY) {
        Some(hit) => hit,
        None => return scene.background,
    };

    let local = shade(scene, bvh, &hit, ray, options, rng);

    if depth == 0 {
        return local;
    }

    if options.has(Feature::Refraction) && hit.material.transparency > 0.0 {
        return trace_transparent(scene, bvh, ray, &hit, options, rng, depth, local);
    }

    if !options.has(Feature::Reflections) || hit.material.reflectivity <= 0.0 {
        return local;
    }

    let reflectivity = hit.material.reflectivity.clamp(0.0, 1.0);
    let reflected_dir = ray.direction.reflect(hit.normal);
    let reflected_ray = Ray::new(hit.point + reflected_dir * 1e-4, reflected_dir);
    let reflected = trace(scene, bvh, &reflected_ray, options, rng, depth - 1);

    color_blend(local, reflected, reflectivity)
}

/// Trace reflection and refraction through a transparent surface.
fn trace_transparent(
    scene: &Scene,
    bvh: Option<&Bvh>,
    ray: &Ray,
    hit: &Hit,
    options: &RenderOptions,
    rng: &mut Rng,
    depth: u32,
    local: Color,
) -> Color {
    let transparency = hit.material.transparency.clamp(0.0, 1.0);
    let ior = hit.material.refractive_index.max(1.0);
    // Orient the normal against the incoming ray and pick the index ratio.
    let (normal, eta) = if ray.direction.dot(hit.normal) < 0.0 {
        (hit.normal, 1.0 / ior)
    } else {
        (hit.normal * -1.0, ior)
    };
    let cos_i = (-ray.direction.dot(normal)).clamp(0.0, 1.0);

    let reflected_dir = ray.direction.reflect(normal);
    let reflected_ray = Ray::new(hit.point + reflected_dir * 1e-4, reflected_dir);
    let reflected = trace(scene, bvh, &reflected_ray, options, rng, depth - 1);

    let transmitted = match refract(ray.direction, normal, eta) {
        Some(refracted_dir) => {
            let refracted_ray = Ray::new(hit.point + refracted_dir * 1e-4, refracted_dir);
            let refracted = trace(scene, bvh, &refracted_ray, options, rng, depth - 1);
            let fresnel = fresnel_reflectance(cos_i, ior);
            color_blend(refracted, reflected, fresnel)
        }
        // Total internal reflection: all light is reflected.
        None => reflected,
    };

    let tinted = color_mul(transmitted, hit.albedo());
    color_blend(local, tinted, transparency)
}

/// Refract `direction` across `normal` with index ratio `eta` (n1 / n2).
///
/// `normal` must point against `direction`. Returns `None` on total internal
/// reflection.
fn refract(direction: Vec3, normal: Vec3, eta: f64) -> Option<Vec3> {
    let cos_i = -direction.dot(normal);
    let sin2_t = eta * eta * (1.0 - cos_i * cos_i);
    if sin2_t > 1.0 {
        return None;
    }
    let cos_t = (1.0 - sin2_t).sqrt();
    Some((direction * eta + normal * (eta * cos_i - cos_t)).normalized())
}

/// Schlick's approximation of Fresnel reflectance.
fn fresnel_reflectance(cos_i: f64, ior: f64) -> f64 {
    let r0 = ((1.0 - ior) / (1.0 + ior)).powi(2);
    r0 + (1.0 - r0) * (1.0 - cos_i).powi(5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::{Checker, Material, Pattern};
    use crate::math::Vec3;
    use crate::options::DEFAULT_MAX_DEPTH;
    use crate::scene::{Object, Plane, Sphere};
    use crate::test_util::test_scene;

    #[test]
    fn trace_returns_background_on_miss() {
        let scene = test_scene(vec![], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let mut rng = Rng::new(1);
        assert_eq!(
            trace(
                &scene,
                None,
                &ray,
                &RenderOptions::default(),
                &mut rng,
                DEFAULT_MAX_DEPTH
            ),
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
        let color = trace(
            &scene,
            None,
            &ray,
            &RenderOptions::from_quality(0),
            &mut rng,
            DEFAULT_MAX_DEPTH,
        );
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
        let color = trace(
            &scene,
            None,
            &ray,
            &RenderOptions::default(),
            &mut rng,
            DEFAULT_MAX_DEPTH,
        );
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
        let color = trace(&scene, None, &ray, &options, &mut rng, DEFAULT_MAX_DEPTH);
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

    #[test]
    fn refracts_at_normal_incidence() {
        let direction = Vec3::new(0.0, 0.0, -1.0);
        let normal = Vec3::new(0.0, 0.0, 1.0);
        let refracted = refract(direction, normal, 1.0 / 1.5).unwrap();
        assert!((refracted.z + 1.0).abs() < 1e-9);
        assert!(refracted.x.abs() < 1e-9);
        assert!(refracted.y.abs() < 1e-9);
    }

    #[test]
    fn total_internal_reflection_returns_none() {
        let direction = Vec3::new(0.8, 0.0, -0.6);
        let normal = Vec3::new(0.0, 0.0, 1.0);
        assert!(refract(direction, normal, 1.5).is_none());
    }

    #[test]
    fn fresnel_at_normal_incidence_is_about_four_percent() {
        let fresnel = fresnel_reflectance(1.0, 1.5);
        assert!((fresnel - 0.04).abs() < 1e-3);
    }

    #[test]
    fn glass_sphere_transmits_the_background() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::glass([1.0, 1.0, 1.0]),
        });
        let scene = test_scene(vec![sphere], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = trace(
            &scene,
            None,
            &ray,
            &RenderOptions::default(),
            &mut rng,
            DEFAULT_MAX_DEPTH,
        );
        assert!((color[0] - 0.1).abs() < 1e-6);
        assert!((color[1] - 0.2).abs() < 1e-6);
        assert!((color[2] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn refraction_can_be_disabled() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::glass([1.0, 1.0, 1.0]),
        });
        let scene = test_scene(vec![sphere], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let mut options = RenderOptions::default();
        options.disable(Feature::Refraction);

        let mut rng = Rng::new(1);
        let color = trace(&scene, None, &ray, &options, &mut rng, DEFAULT_MAX_DEPTH);
        // Without refraction, the glass behaves like an opaque matte surface.
        assert!((color[0] - 0.05).abs() < 1e-9);
    }

    #[test]
    fn rendering_is_deterministic() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::glossy([1.0, 0.0, 0.0], 10.0),
        });
        let scene = test_scene(vec![sphere], vec![]);
        let options = RenderOptions::default();

        let first = render(&scene, &options);
        let second = render(&scene, &options);
        assert_eq!(first.pixels, second.pixels);
    }

    #[test]
    fn depth_of_field_rendering_is_deterministic() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::glossy([1.0, 0.0, 0.0], 10.0),
        });
        let mut scene = test_scene(vec![sphere], vec![]);
        scene.camera.aperture = 0.2;
        scene.camera.focus_distance = 3.0;
        let options = RenderOptions::default();

        let first = render(&scene, &options);
        let second = render(&scene, &options);
        assert_eq!(first.pixels, second.pixels);
    }

    #[test]
    fn depth_of_field_feature_can_be_disabled() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::glossy([1.0, 0.0, 0.0], 10.0),
        });
        let mut scene = test_scene(vec![sphere], vec![]);
        scene.camera.aperture = 0.2;
        scene.camera.focus_distance = 3.0;

        let mut pinhole_scene = scene.clone();
        pinhole_scene.camera.aperture = 0.0;
        let pinhole = render(&pinhole_scene, &RenderOptions::default());

        let mut options = RenderOptions::default();
        options.disable(Feature::DepthOfField);
        let disabled = render(&scene, &options);
        assert_eq!(pinhole.pixels, disabled.pixels);
    }

    #[test]
    fn shuffled_indices_is_a_permutation() {
        let order = shuffled_indices(100);
        assert_eq!(order.len(), 100);
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..100).collect::<Vec<_>>());
        assert_ne!(order, (0..100).collect::<Vec<_>>());
    }

    #[test]
    fn progress_callback_receives_every_pixel() {
        let mut scene = test_scene(vec![], vec![]);
        scene.image.width = 4;
        scene.image.height = 3;
        let options = RenderOptions::default();

        let seen = std::sync::Mutex::new(Vec::new());
        let image = render_with_progress(&scene, &options, |index, pixel| {
            seen.lock().unwrap().push((index, pixel));
        });

        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.len(), 12);
        let mut indices: Vec<usize> = seen.iter().map(|(index, _)| *index).collect();
        indices.sort_unstable();
        assert_eq!(indices, (0..12).collect::<Vec<_>>());
        for (index, pixel) in seen {
            assert_eq!(image.pixels[index], pixel);
        }
    }

    #[test]
    fn checker_pattern_varies_across_a_plane() {
        let plane = Object::Plane(Plane {
            point: [0.0, 0.0, -1.0],
            normal: [0.0, 0.0, 1.0],
            material: Material {
                pattern: Some(Pattern::Checker(Checker {
                    color_a: [1.0, 0.0, 0.0],
                    color_b: [0.0, 0.0, 1.0],
                    scale: 1.0,
                })),
                ..Material::matte([0.0, 0.0, 0.0])
            },
        });
        let mut scene = test_scene(vec![plane], vec![]);
        scene.image.width = 2;
        scene.image.height = 2;
        let options = RenderOptions::from_quality(0);
        let image = render(&scene, &options);
        assert!(image.pixels.contains(&[255, 0, 0]));
        assert!(image.pixels.contains(&[0, 0, 255]));
    }

    #[test]
    fn cancel_token_is_shared_between_clones() {
        let token = CancelToken::new();
        let clone = token.clone();
        assert!(!token.is_cancelled());
        clone.cancel();
        assert!(token.is_cancelled());
    }

    #[test]
    fn cancelled_render_skips_all_pixels() {
        let mut scene = test_scene(vec![], vec![]);
        scene.image.width = 10;
        scene.image.height = 10;
        let options = RenderOptions::default();
        let cancel = CancelToken::new();
        cancel.cancel();

        let seen = std::sync::atomic::AtomicUsize::new(0);
        let image = render_with_progress_cancellable(&scene, &options, &cancel, |_, _| {
            seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });

        assert_eq!(seen.load(std::sync::atomic::Ordering::Relaxed), 0);
        assert_eq!(image.pixels.len(), 100);
        assert!(image.pixels.iter().all(|&pixel| pixel == [0, 0, 0]));
    }

    #[test]
    fn uncancelled_render_renders_every_pixel() {
        let mut scene = test_scene(vec![], vec![]);
        scene.image.width = 4;
        scene.image.height = 3;
        let options = RenderOptions::default();
        let cancel = CancelToken::new();

        let seen = std::sync::atomic::AtomicUsize::new(0);
        let image = render_with_progress_cancellable(&scene, &options, &cancel, |_, _| {
            seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });

        assert_eq!(seen.load(std::sync::atomic::Ordering::Relaxed), 12);
        assert_eq!(image.pixels.len(), 12);
    }
}
