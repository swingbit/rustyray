//! Local surface shading: diffuse, specular, and shadows.

use crate::bvh::{closest_hit, Bvh};
use crate::color::{color_add, color_mul, color_scale, Color};
use crate::intersect::Hit;
use crate::math::{Ray, Vec3};
use crate::options::{Feature, RenderOptions};
use crate::rng::Rng;
use crate::scene::{Light, Scene};

/// Fraction of a surface's color that is always visible, even when unlit.
const AMBIENT: f64 = 0.05;

/// Number of shadow-ray samples used per light for soft shadows.
const SOFT_SHADOW_SAMPLES: u32 = 32;

/// Shade a surface point using Lambertian diffuse and Blinn-Phong specular
/// lighting from every light.
pub fn shade(
    scene: &Scene,
    bvh: Option<&Bvh>,
    hit: &Hit,
    ray: &Ray,
    options: &RenderOptions,
    rng: &mut Rng,
) -> Color {
    // Fast path: no lighting and no shadows means the flat surface color.
    if !options.has(Feature::Diffuse) && !options.has(Feature::Shadows) {
        return hit.albedo();
    }

    if !options.has(Feature::Diffuse) {
        return flat_shadowed_color(scene, bvh, hit, options, rng);
    }

    let view = ray.direction * -1.0;
    let mut color = color_scale(hit.albedo(), AMBIENT);

    for light in &scene.lights {
        let to_light = light.position() - hit.point;
        let distance = to_light.length();
        let dir = to_light * (1.0 / distance);
        if hit.normal.dot(dir) <= 0.0 {
            continue;
        }
        let visibility = light_visibility(scene, bvh, hit, light, dir, distance, options, rng);
        color = color_add(color, light_contribution(hit, light, dir, view, visibility));
    }

    color
}

/// Flat surface color, darkened by the fraction of lights that are blocked.
fn flat_shadowed_color(
    scene: &Scene,
    bvh: Option<&Bvh>,
    hit: &Hit,
    options: &RenderOptions,
    rng: &mut Rng,
) -> Color {
    if scene.lights.is_empty() {
        return hit.albedo();
    }

    let mut visible_sum = [0.0; 3];
    for light in &scene.lights {
        let to_light = light.position() - hit.point;
        let distance = to_light.length();
        let dir = to_light * (1.0 / distance);
        let visibility = light_visibility(scene, bvh, hit, light, dir, distance, options, rng);
        visible_sum[0] += visibility[0];
        visible_sum[1] += visibility[1];
        visible_sum[2] += visibility[2];
    }

    let inv = 1.0 / scene.lights.len() as f64;
    let visibility = [
        visible_sum[0] * inv,
        visible_sum[1] * inv,
        visible_sum[2] * inv,
    ];
    let factor = [
        AMBIENT + (1.0 - AMBIENT) * visibility[0],
        AMBIENT + (1.0 - AMBIENT) * visibility[1],
        AMBIENT + (1.0 - AMBIENT) * visibility[2],
    ];
    color_mul(hit.albedo(), factor)
}

/// Diffuse plus specular contribution of a single light.
fn light_contribution(
    hit: &Hit,
    light: &Light,
    dir: Vec3,
    view: Vec3,
    visibility: Color,
) -> Color {
    let cos = hit.normal.dot(dir).max(0.0);
    if cos <= 0.0 {
        return [0.0, 0.0, 0.0];
    }

    let diffuse = color_scale(
        color_mul(color_mul(hit.albedo(), light.color), visibility),
        light.intensity * cos,
    );

    // Blinn-Phong specular highlight using the half vector between light and view.
    let half = (dir + view).normalized();
    let spec = hit.normal.dot(half).max(0.0).powf(hit.material.shininess);
    let specular = color_scale(
        color_mul(color_mul(hit.material.specular, light.color), visibility),
        light.intensity * spec,
    );

    color_add(diffuse, specular)
}

/// Fraction of `light` visible from `hit`, per color channel.
///
/// `[1.0, 1.0, 1.0]` means fully lit; `[0.0, 0.0, 0.0]` means fully shadowed.
fn light_visibility(
    scene: &Scene,
    bvh: Option<&Bvh>,
    hit: &Hit,
    light: &Light,
    dir: Vec3,
    distance: f64,
    options: &RenderOptions,
    rng: &mut Rng,
) -> Color {
    if !options.has(Feature::Shadows) {
        return [1.0, 1.0, 1.0];
    }

    if options.has(Feature::SoftShadows) && light.radius > 0.0 {
        soft_visibility(scene, bvh, hit, light, rng)
    } else {
        shadow_transmittance(scene, bvh, hit, dir, distance)
    }
}

/// Average transmittance over samples on a spherical area light.
fn soft_visibility(
    scene: &Scene,
    bvh: Option<&Bvh>,
    hit: &Hit,
    light: &Light,
    rng: &mut Rng,
) -> Color {
    let mut visible = [0.0; 3];
    for _ in 0..SOFT_SHADOW_SAMPLES {
        let sample = light.position() + rng.unit_vector() * light.radius;
        let to_sample = sample - hit.point;
        let sample_distance = to_sample.length();
        let sample_dir = to_sample * (1.0 / sample_distance);
        let transmittance = shadow_transmittance(scene, bvh, hit, sample_dir, sample_distance);
        visible[0] += transmittance[0];
        visible[1] += transmittance[1];
        visible[2] += transmittance[2];
    }
    let inv = 1.0 / SOFT_SHADOW_SAMPLES as f64;
    [visible[0] * inv, visible[1] * inv, visible[2] * inv]
}

/// Fraction of light that reaches `hit` from a light at `distance` along `dir`.
///
/// Opaque blockers return black. Transparent blockers attenuate the light by
/// `(1 - transparency) + transparency * albedo` when the ray enters them, and
/// the ray continues to look for further blockers.
fn shadow_transmittance(
    scene: &Scene,
    bvh: Option<&Bvh>,
    hit: &Hit,
    dir: Vec3,
    distance: f64,
) -> Color {
    let mut transmittance = [1.0, 1.0, 1.0];
    let mut origin = hit.point + hit.normal * 1e-4;
    let mut remaining = distance;

    loop {
        let shadow_ray = Ray::new(origin, dir);
        let blocker = match closest_hit(scene, bvh, &shadow_ray, remaining) {
            Some(blocker) if blocker.t < remaining => blocker,
            _ => break,
        };

        let transparency = blocker.material.transparency.clamp(0.0, 1.0);
        if transparency <= 0.0 {
            return [0.0, 0.0, 0.0];
        }

        // Attenuate once per object, when the ray enters it.
        if dir.dot(blocker.normal) < 0.0 {
            let albedo = blocker.albedo();
            for c in 0..3 {
                transmittance[c] *= transparency * albedo[c];
            }
        }

        remaining -= blocker.t;
        origin = blocker.point + dir * 1e-4;

        if transmittance.iter().all(|&t| t <= 1e-6) {
            return [0.0, 0.0, 0.0];
        }
    }

    transmittance
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Material;
    use crate::math::Vec3;
    use crate::scene::{Light, Object, Plane, Sphere};
    use crate::test_util::test_scene;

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
        let hit = Hit {
            t: 2.0,
            point: Vec3::new(0.0, 0.0, -2.0),
            normal: Vec3::new(0.0, 0.0, 1.0),
            material: Material::matte([1.0, 0.0, 0.0]),
            u: 0.0,
            v: 0.0,
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &RenderOptions::default(), &mut rng);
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
        let hit = Hit {
            t: 2.0,
            point: Vec3::new(0.0, 0.0, -2.0),
            normal: Vec3::new(0.0, 0.0, 1.0),
            material: Material::matte([1.0, 0.0, 0.0]),
            u: 0.0,
            v: 0.0,
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &RenderOptions::default(), &mut rng);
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
            u: 0.0,
            v: 0.0,
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &RenderOptions::default(), &mut rng);
        // The sphere blocks the light, so only ambient remains.
        assert!((color[0] - 0.025).abs() < 1e-9);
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
            u: 0.0,
            v: 0.0,
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &RenderOptions::from_quality(1), &mut rng);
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
        let mut options = RenderOptions::default();
        options.disable(Feature::Diffuse);
        options.disable(Feature::SoftShadows);
        options.disable(Feature::Reflections);
        options.disable(Feature::Gamma);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        // Point on the plane directly under the sphere: shadowed.
        let shadowed = Hit {
            t: 0.0,
            point: Vec3::new(0.0, -1.0, -3.6),
            normal: Vec3::new(0.0, 1.0, 0.0),
            material: Material::matte([0.5, 0.5, 0.5]),
            u: 0.0,
            v: 0.0,
        };
        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &shadowed, &ray, &options, &mut rng);
        assert!((color[0] - 0.025).abs() < 1e-9);

        // Point on the plane far from the sphere: lit.
        let lit = Hit {
            t: 0.0,
            point: Vec3::new(3.0, -1.0, -3.0),
            normal: Vec3::new(0.0, 1.0, 0.0),
            material: Material::matte([0.5, 0.5, 0.5]),
            u: 0.0,
            v: 0.0,
        };
        let color = shade(&scene, None, &lit, &ray, &options, &mut rng);
        assert!((color[0] - 0.5).abs() < 1e-9);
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
        let mut options = RenderOptions::default();
        options.disable(Feature::Diffuse);
        options.disable(Feature::Reflections);
        options.disable(Feature::Gamma);
        let hit = Hit {
            t: 0.0,
            point: Vec3::new(1.1, -1.0, 0.0),
            normal: Vec3::new(0.0, 1.0, 0.0),
            material: Material::matte([1.0, 1.0, 1.0]),
            u: 0.0,
            v: 0.0,
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &options, &mut rng);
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
        let hit = Hit {
            t: 2.0,
            point: Vec3::new(0.0, 0.0, -2.0),
            normal: Vec3::new(0.0, 0.0, 1.0),
            material: Material::glossy([0.0, 0.0, 0.0], 10.0),
            u: 0.0,
            v: 0.0,
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &RenderOptions::default(), &mut rng);
        // Albedo is black, so only the specular highlight contributes.
        assert!((color[0] - 1.0).abs() < 1e-9);
        assert!((color[1] - 1.0).abs() < 1e-9);
        assert!((color[2] - 1.0).abs() < 1e-9);
    }

    fn shadow_test_scene(sphere_material: Material) -> (Scene, Hit, Ray) {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: sphere_material,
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
            u: 0.0,
            v: 0.0,
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        (scene, hit, ray)
    }

    #[test]
    fn transparent_object_lets_light_through() {
        let (scene, hit, ray) = shadow_test_scene(Material::glass([1.0, 1.0, 1.0]));
        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &RenderOptions::default(), &mut rng);
        // The glass sphere is fully transparent, so the light reaches the plane.
        assert!((color[0] - 0.4537).abs() < 1e-3);
    }

    #[test]
    fn transparent_object_tints_the_shadow() {
        let (scene, hit, ray) =
            shadow_test_scene(Material::transparent([1.0, 0.5, 0.5], 1.5));
        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &RenderOptions::default(), &mut rng);
        // Red passes fully; green and blue are halved by the glass tint.
        assert!((color[0] - 0.4537).abs() < 1e-3);
        assert!((color[1] - 0.2394).abs() < 1e-3);
        assert!((color[2] - 0.2394).abs() < 1e-3);
    }

    #[test]
    fn partial_transparency_darkens_the_shadow() {
        let mut material = Material::glass([1.0, 1.0, 1.0]);
        material.transparency = 0.5;
        let (scene, hit, ray) = shadow_test_scene(material);
        let mut rng = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &RenderOptions::default(), &mut rng);
        // Half the light is blocked.
        assert!((color[0] - 0.2394).abs() < 1e-3);
    }

    #[test]
    fn back_facing_light_skips_shadow_sampling() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let light = Light {
            position: [0.0, 0.0, -10.0],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            radius: 1.0,
        };
        let scene = test_scene(vec![sphere], vec![light]);
        let hit = Hit {
            t: 2.0,
            point: Vec3::new(0.0, 0.0, -2.0),
            normal: Vec3::new(0.0, 0.0, 1.0),
            material: Material::matte([1.0, 0.0, 0.0]),
            u: 0.0,
            v: 0.0,
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));

        let mut rng = Rng::new(1);
        let mut reference = Rng::new(1);
        let color = shade(&scene, None, &hit, &ray, &RenderOptions::default(), &mut rng);
        // The light is behind the surface, so only ambient remains.
        assert!((color[0] - 0.05).abs() < 1e-9);
        // No shadow samples were drawn for the back-facing light.
        assert_eq!(rng.next_u64(), reference.next_u64());
    }
}
