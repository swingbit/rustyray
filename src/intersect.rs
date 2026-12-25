//! Ray–object intersection and closest-hit search.

use crate::material::Material;
use crate::math::{Ray, Vec3};
use crate::scene::{Object, Plane, Scene, Sphere};

/// The nearest surface a ray hit.
pub struct Hit {
    /// Distance along the ray to the hit point.
    pub t: f64,
    /// World-space point where the ray met the surface.
    pub point: Vec3,
    /// Unit surface normal at the hit point.
    pub normal: Vec3,
    /// Surface material of the object that was hit.
    pub material: Material,
}

/// Find the nearest object hit by `ray`, if any.
pub fn closest_hit(scene: &Scene, ray: &Ray) -> Option<Hit> {
    let mut closest: Option<Hit> = None;

    for object in &scene.objects {
        let hit = match object {
            Object::Sphere(sphere) => intersect_sphere(ray, sphere),
            Object::Plane(plane) => intersect_plane(ray, plane),
        };

        if let Some(hit) = hit {
            if closest.as_ref().map_or(true, |c| hit.t < c.t) {
                closest = Some(hit);
            }
        }
    }

    closest
}

/// Return the hit at which `ray` meets `sphere`, if it does.
fn intersect_sphere(ray: &Ray, sphere: &Sphere) -> Option<Hit> {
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

    let t = if t1 > 0.0 {
        t1
    } else if t2 > 0.0 {
        t2
    } else {
        return None;
    };

    let point = ray.at(t);
    let normal = (point - sphere.center()).normalized();
    Some(Hit {
        t,
        point,
        normal,
        material: sphere.material,
    })
}

/// Return the hit at which `ray` meets `plane`, if it does.
fn intersect_plane(ray: &Ray, plane: &Plane) -> Option<Hit> {
    let normal = plane.normal().normalized();
    let denom = normal.dot(ray.direction);
    if denom.abs() < 1e-9 {
        return None;
    }

    let t = (plane.point() - ray.origin).dot(normal) / denom;
    if t <= 0.0 {
        return None;
    }

    Some(Hit {
        t,
        point: ray.at(t),
        normal,
        material: plane.material,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Material;
    use crate::math::Vec3;
    use crate::test_util::test_scene;

    #[test]
    fn ray_hits_sphere_in_front_of_it() {
        let sphere = Sphere {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_sphere(&ray, &sphere).expect("ray should hit the sphere");
        assert!((hit.t - 4.0).abs() < 1e-9);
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
}
