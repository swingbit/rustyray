//! Ray–object intersection and closest-hit search.
//!
//! Each intersection routine also computes surface UV coordinates for
//! procedural patterns. UVs are in world units for most shapes: planes and
//! disks use a tangent-plane projection, boxes use the two in-face
//! coordinates, and spheres, cylinders, and cones use arc length.

use crate::color::Color;
use crate::material::Material;
use crate::math::{quadratic_roots, Ray, Vec3};
use crate::scene::{BoxShape, Cone, Cylinder, Disk, Object, Plane, Scene, Sphere};

/// Tolerance for rejecting self-intersections and degenerate inputs.
const EPSILON: f64 = 1e-9;
/// Tolerance for treating a direction component as zero.
const DIRECTION_EPSILON: f64 = 1e-12;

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
    /// Horizontal surface coordinate, in world units for most shapes.
    pub u: f64,
    /// Vertical surface coordinate, in world units for most shapes.
    pub v: f64,
}

impl Hit {
    /// Surface color at the hit point, resolving any procedural pattern.
    pub fn albedo(&self) -> Color {
        self.material.albedo_at(self.u, self.v)
    }
}

/// World-space `(u, v)` coordinates for a point on a plane with unit `normal`.
fn planar_uv(point: Vec3, origin: Vec3, normal: Vec3) -> (f64, f64) {
    let (tangent, bitangent, _) = normal.orthonormal_basis();
    let offset = point - origin;
    (offset.dot(tangent), offset.dot(bitangent))
}

/// Arc-length `(u, v)` coordinates on a sphere of `radius`.
fn spherical_uv(offset: Vec3, radius: f64) -> (f64, f64) {
    let dir = offset.normalized();
    let u = dir.z.atan2(dir.x) * radius;
    let v = dir.y.clamp(-1.0, 1.0).asin() * radius;
    (u, v)
}

/// Find the nearest object hit by `ray`, if any.
pub fn closest_hit(scene: &Scene, ray: &Ray) -> Option<Hit> {
    let mut closest: Option<Hit> = None;

    for object in &scene.objects {
        if let Some(hit) = intersect_object(object, ray) {
            if closest.as_ref().is_none_or(|c| hit.t < c.t) {
                closest = Some(hit);
            }
        }
    }

    closest
}

/// Intersect a single object, including transformed objects and groups.
pub(crate) fn intersect_object(object: &Object, ray: &Ray) -> Option<Hit> {
    match object {
        Object::Sphere(sphere) => intersect_sphere(ray, sphere),
        Object::Plane(plane) => intersect_plane(ray, plane),
        Object::Box(box_shape) => intersect_box(ray, box_shape),
        Object::Cylinder(cylinder) => intersect_cylinder(ray, cylinder),
        Object::Cone(cone) => intersect_cone(ray, cone),
        Object::Disk(disk) => intersect_disk(ray, disk),
        Object::Transformed(transformed) => {
            let local_ray = transformed.affine.inverse_ray(ray);
            let mut hit = intersect_object(&transformed.object, &local_ray)?;
            hit.point = transformed.affine.transform_point(hit.point);
            hit.normal = transformed.affine.transform_normal(hit.normal);
            Some(hit)
        }
        Object::Group(group) => {
            let mut closest: Option<Hit> = None;
            for child in &group.objects {
                if let Some(hit) = intersect_object(child, ray) {
                    if closest.as_ref().is_none_or(|c| hit.t < c.t) {
                        closest = Some(hit);
                    }
                }
            }
            closest
        }
        // Instances are expanded into concrete objects when the scene loads.
        Object::Instance(_) => None,
    }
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

    let t = if t1 > EPSILON {
        t1
    } else if t2 > EPSILON {
        t2
    } else {
        return None;
    };

    let point = ray.at(t);
    let offset = point - sphere.center();
    let normal = offset.normalized();
    let (u, v) = spherical_uv(offset, sphere.radius);
    Some(Hit {
        t,
        point,
        normal,
        material: sphere.material,
        u,
        v,
    })
}

/// Return the hit at which `ray` meets `plane`, if it does.
fn intersect_plane(ray: &Ray, plane: &Plane) -> Option<Hit> {
    let normal = plane.normal().normalized();
    let t = ray_plane_distance(ray, plane.point(), normal)?;
    let point = ray.at(t);
    let (u, v) = planar_uv(point, plane.point(), normal);
    Some(Hit {
        t,
        point,
        normal,
        material: plane.material,
        u,
        v,
    })
}

/// Distance along `ray` to the plane through `point` with unit `normal`.
fn ray_plane_distance(ray: &Ray, point: Vec3, normal: Vec3) -> Option<f64> {
    let denom = normal.dot(ray.direction);
    if denom.abs() < EPSILON {
        return None;
    }
    let t = (point - ray.origin).dot(normal) / denom;
    if t <= EPSILON {
        return None;
    }
    Some(t)
}

/// A local coordinate frame aligned with a shape's axis.
struct LocalFrame {
    u: Vec3,
    v: Vec3,
    axis: Vec3,
}

impl LocalFrame {
    /// Build a frame for `axis`, or `None` if the axis is degenerate.
    fn new(axis: Vec3) -> Option<Self> {
        let len = axis.length();
        if len < EPSILON {
            return None;
        }
        let (u, v, axis) = (axis * (1.0 / len)).orthonormal_basis();
        Some(Self { u, v, axis })
    }

    /// Express a world-space vector in this frame's coordinates.
    fn to_local(&self, vector: Vec3) -> Vec3 {
        Vec3::new(
            vector.dot(self.u),
            vector.dot(self.axis),
            vector.dot(self.v),
        )
    }

    /// Convert a vector from this frame's coordinates back to world space.
    fn to_world(&self, local: Vec3) -> Vec3 {
        self.u * local.x + self.axis * local.y + self.v * local.z
    }
}

/// Keep the nearest of the candidate hits seen so far.
fn keep_nearest(best: &mut Option<(f64, Vec3)>, t: f64, normal: Vec3) {
    if best.is_none_or(|(best_t, _)| t < best_t) {
        *best = Some((t, normal));
    }
}

/// Return the hit at which `ray` meets an axis-aligned box, if it does.
///
/// Uses the slab method: intersect the ray with each pair of parallel faces
/// and keep the overlapping interval.
fn intersect_box(ray: &Ray, box_shape: &BoxShape) -> Option<Hit> {
    let half = box_shape.size() * 0.5;
    if half.x <= 0.0 || half.y <= 0.0 || half.z <= 0.0 {
        return None;
    }
    let center = box_shape.center();
    let min = center - half;
    let max = center + half;

    let origins = [ray.origin.x, ray.origin.y, ray.origin.z];
    let directions = [ray.direction.x, ray.direction.y, ray.direction.z];
    let mins = [min.x, min.y, min.z];
    let maxs = [max.x, max.y, max.z];

    let mut t_min = f64::NEG_INFINITY;
    let mut t_max = f64::INFINITY;
    let mut t_min_axis = 0;
    let mut t_min_sign = 0.0;
    let mut t_max_axis = 0;
    let mut t_max_sign = 0.0;

    for axis in 0..3 {
        if directions[axis].abs() < DIRECTION_EPSILON {
            if origins[axis] < mins[axis] || origins[axis] > maxs[axis] {
                return None;
            }
            continue;
        }

        let mut t1 = (mins[axis] - origins[axis]) / directions[axis];
        let mut t2 = (maxs[axis] - origins[axis]) / directions[axis];
        let mut entry_sign = -1.0;
        let mut exit_sign = 1.0;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
            entry_sign = 1.0;
            exit_sign = -1.0;
        }

        if t1 > t_min {
            t_min = t1;
            t_min_axis = axis;
            t_min_sign = entry_sign;
        }
        if t2 < t_max {
            t_max = t2;
            t_max_axis = axis;
            t_max_sign = exit_sign;
        }
        if t_min > t_max {
            return None;
        }
    }

    let (t, axis, sign) = if t_min > EPSILON {
        (t_min, t_min_axis, t_min_sign)
    } else if t_max > EPSILON && t_max.is_finite() {
        (t_max, t_max_axis, t_max_sign)
    } else {
        return None;
    };

    let normal = match axis {
        0 => Vec3::new(sign, 0.0, 0.0),
        1 => Vec3::new(0.0, sign, 0.0),
        _ => Vec3::new(0.0, 0.0, sign),
    };

    let point = ray.at(t);
    let (u, v) = match axis {
        0 => (point.y, point.z),
        1 => (point.x, point.z),
        _ => (point.x, point.y),
    };

    Some(Hit {
        t,
        point,
        normal,
        material: box_shape.material,
        u,
        v,
    })
}

/// Return the hit at which `ray` meets a finite cylinder, if it does.
fn intersect_cylinder(ray: &Ray, cylinder: &Cylinder) -> Option<Hit> {
    if cylinder.radius <= 0.0 || cylinder.height <= 0.0 {
        return None;
    }
    let frame = LocalFrame::new(cylinder.axis())?;
    let o = frame.to_local(ray.origin - cylinder.center());
    let d = frame.to_local(ray.direction);
    let radius = cylinder.radius;
    let half_height = cylinder.height * 0.5;

    let mut best: Option<(f64, Vec3)> = None;

    // Side surface: x^2 + z^2 = radius^2, with |y| <= half_height.
    let a = d.x * d.x + d.z * d.z;
    let b = 2.0 * (o.x * d.x + o.z * d.z);
    let c = o.x * o.x + o.z * o.z - radius * radius;
    for t in quadratic_roots(a, b, c).into_iter().flatten() {
        if t > EPSILON {
            let y = o.y + t * d.y;
            if y >= -half_height && y <= half_height {
                let x = o.x + t * d.x;
                let z = o.z + t * d.z;
                keep_nearest(&mut best, t, Vec3::new(x, 0.0, z).normalized());
            }
        }
    }

    // Caps: y = ±half_height, with x^2 + z^2 <= radius^2.
    if d.y.abs() > DIRECTION_EPSILON {
        for (cap_y, normal_y) in [(-half_height, -1.0), (half_height, 1.0)] {
            let t = (cap_y - o.y) / d.y;
            if t > EPSILON {
                let x = o.x + t * d.x;
                let z = o.z + t * d.z;
                if x * x + z * z <= radius * radius {
                    keep_nearest(&mut best, t, Vec3::new(0.0, normal_y, 0.0));
                }
            }
        }
    }

    let (t, local_normal) = best?;
    let local_point = o + d * t;
    // Cap normals point along the axis, so their local y component is ±1.
    let (u, v) = if local_normal.y.abs() > 0.5 {
        (local_point.x, local_point.z)
    } else {
        (local_point.z.atan2(local_point.x) * radius, local_point.y)
    };
    Some(Hit {
        t,
        point: ray.at(t),
        normal: frame.to_world(local_normal).normalized(),
        material: cylinder.material,
        u,
        v,
    })
}

/// Return the hit at which `ray` meets a finite cone, if it does.
fn intersect_cone(ray: &Ray, cone: &Cone) -> Option<Hit> {
    if cone.radius <= 0.0 || cone.height <= 0.0 {
        return None;
    }
    let frame = LocalFrame::new(cone.axis())?;
    let o = frame.to_local(ray.origin - cone.center());
    let d = frame.to_local(ray.direction);
    let radius = cone.radius;
    let height = cone.height;
    let half_height = height * 0.5;

    // Shift local coordinates so the base is at y = 0 and the apex at y = height.
    let oy = o.y + half_height;
    let dy = d.y;
    let k = radius / height;
    let k2 = k * k;

    let mut best: Option<(f64, Vec3)> = None;

    // Side surface: x^2 + z^2 = k^2 (height - y)^2, with 0 <= y <= height.
    let a = d.x * d.x + d.z * d.z - k2 * dy * dy;
    let b = 2.0 * (o.x * d.x + o.z * d.z + k2 * (height - oy) * dy);
    let c = o.x * o.x + o.z * o.z - k2 * (height - oy) * (height - oy);
    for t in quadratic_roots(a, b, c).into_iter().flatten() {
        if t > EPSILON {
            let y = oy + t * dy;
            if y >= 0.0 && y <= height {
                let x = o.x + t * d.x;
                let z = o.z + t * d.z;
                let normal = Vec3::new(x, k2 * (height - y), z);
                if normal.length() > EPSILON {
                    keep_nearest(&mut best, t, normal.normalized());
                }
            }
        }
    }

    // Base cap: y = 0, with x^2 + z^2 <= radius^2.
    if dy.abs() > DIRECTION_EPSILON {
        let t = -oy / dy;
        if t > EPSILON {
            let x = o.x + t * d.x;
            let z = o.z + t * d.z;
            if x * x + z * z <= radius * radius {
                keep_nearest(&mut best, t, Vec3::new(0.0, -1.0, 0.0));
            }
        }
    }

    let (t, local_normal) = best?;
    let local_point = o + d * t;
    // The base cap normal points along the axis, so its local y component is -1.
    let (u, v) = if local_normal.y.abs() > 0.5 {
        (local_point.x, local_point.z)
    } else {
        (
            local_point.z.atan2(local_point.x) * radius,
            local_point.y + half_height,
        )
    };
    Some(Hit {
        t,
        point: ray.at(t),
        normal: frame.to_world(local_normal).normalized(),
        material: cone.material,
        u,
        v,
    })
}

/// Return the hit at which `ray` meets a disk, if it does.
fn intersect_disk(ray: &Ray, disk: &Disk) -> Option<Hit> {
    if disk.radius <= 0.0 {
        return None;
    }
    let normal = disk.normal();
    if normal.length() < EPSILON {
        return None;
    }
    let normal = normal.normalized();
    let center = disk.center();
    let t = ray_plane_distance(ray, center, normal)?;
    let point = ray.at(t);
    let offset = point - center;
    if offset.dot(offset) > disk.radius * disk.radius {
        return None;
    }
    let (u, v) = planar_uv(point, center, normal);
    Some(Hit {
        t,
        point,
        normal,
        material: disk.material,
        u,
        v,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Material;
    use crate::math::Vec3;
    use crate::scene::{Group, TransformedObject};
    use crate::test_util::test_scene;
    use crate::transform::Transform;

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

    #[test]
    fn ray_hits_box_front_face() {
        let box_shape = BoxShape {
            center: [0.0, 0.0, -5.0],
            size: [2.0, 2.0, 2.0],
            material: Material::matte([1.0, 0.0, 0.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_box(&ray, &box_shape).expect("ray should hit the box");
        assert!((hit.t - 4.0).abs() < 1e-9);
        assert!((hit.normal.z - 1.0).abs() < 1e-9);
        assert!(hit.normal.x.abs() < 1e-9);
        assert!(hit.normal.y.abs() < 1e-9);
    }

    #[test]
    fn ray_misses_box() {
        let box_shape = BoxShape {
            center: [0.0, 0.0, -5.0],
            size: [2.0, 2.0, 2.0],
            material: Material::matte([1.0, 0.0, 0.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 2.0, -1.0));
        assert!(intersect_box(&ray, &box_shape).is_none());
    }

    #[test]
    fn ray_inside_box_hits_exit_face() {
        let box_shape = BoxShape {
            center: [0.0, 0.0, -5.0],
            size: [2.0, 2.0, 2.0],
            material: Material::matte([1.0, 0.0, 0.0]),
        };
        let ray = Ray::new(Vec3::new(0.0, 0.0, -5.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_box(&ray, &box_shape).expect("ray should exit the box");
        assert!((hit.t - 1.0).abs() < 1e-9);
        assert!((hit.normal.z + 1.0).abs() < 1e-9);
    }

    #[test]
    fn ray_hits_cylinder_side() {
        let cylinder = Cylinder {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 1.0, 0.0],
            material: Material::matte([0.0, 1.0, 0.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_cylinder(&ray, &cylinder).expect("ray should hit the cylinder");
        assert!((hit.t - 4.0).abs() < 1e-9);
        assert!((hit.normal.z - 1.0).abs() < 1e-9);
        assert!(hit.normal.y.abs() < 1e-9);
    }

    #[test]
    fn ray_hits_cylinder_cap() {
        let cylinder = Cylinder {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 1.0, 0.0],
            material: Material::matte([0.0, 1.0, 0.0]),
        };
        let ray = Ray::new(Vec3::new(0.0, 5.0, -5.0), Vec3::new(0.0, -1.0, 0.0));
        let hit = intersect_cylinder(&ray, &cylinder).expect("ray should hit the top cap");
        assert!((hit.t - 4.0).abs() < 1e-9);
        assert!((hit.normal.y - 1.0).abs() < 1e-9);
    }

    #[test]
    fn cylinder_axis_can_be_changed() {
        let cylinder = Cylinder {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 0.0, 1.0],
            material: Material::matte([0.0, 1.0, 0.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_cylinder(&ray, &cylinder).expect("ray should hit the cylinder cap");
        assert!((hit.t - 4.0).abs() < 1e-9);
        assert!((hit.normal.z - 1.0).abs() < 1e-9);
    }

    #[test]
    fn ray_hits_cone_side() {
        let cone = Cone {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 1.0, 0.0],
            material: Material::matte([1.0, 0.5, 0.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_cone(&ray, &cone).expect("ray should hit the cone");
        assert!((hit.t - 4.5).abs() < 1e-9);
        assert!(hit.normal.z > 0.0);
        assert!(hit.normal.y > 0.0);
    }

    #[test]
    fn ray_hits_cone_base() {
        let cone = Cone {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 1.0, 0.0],
            material: Material::matte([1.0, 0.5, 0.0]),
        };
        let ray = Ray::new(Vec3::new(0.0, -5.0, -5.0), Vec3::new(0.0, 1.0, 0.0));
        let hit = intersect_cone(&ray, &cone).expect("ray should hit the cone base");
        assert!((hit.t - 4.0).abs() < 1e-9);
        assert!((hit.normal.y + 1.0).abs() < 1e-9);
    }

    #[test]
    fn ray_hits_disk() {
        let disk = Disk {
            center: [0.0, 0.0, -5.0],
            normal: [0.0, 0.0, 1.0],
            radius: 1.0,
            material: Material::matte([0.0, 1.0, 1.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_disk(&ray, &disk).expect("ray should hit the disk");
        assert!((hit.t - 5.0).abs() < 1e-9);
        assert!((hit.normal.z - 1.0).abs() < 1e-9);
    }

    #[test]
    fn ray_misses_disk_outside_radius() {
        let disk = Disk {
            center: [0.0, 0.0, -5.0],
            normal: [0.0, 0.0, 1.0],
            radius: 1.0,
            material: Material::matte([0.0, 1.0, 1.0]),
        };
        let ray = Ray::new(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0));
        assert!(intersect_disk(&ray, &disk).is_none());
    }

    #[test]
    fn ray_misses_cylinder() {
        let cylinder = Cylinder {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 1.0, 0.0],
            material: Material::matte([0.0, 1.0, 0.0]),
        };
        let ray = Ray::new(Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 0.0, -1.0));
        assert!(intersect_cylinder(&ray, &cylinder).is_none());
    }

    #[test]
    fn cone_axis_can_be_changed() {
        let cone = Cone {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 0.0, 1.0],
            material: Material::matte([1.0, 0.5, 0.0]),
        };
        // The base is at z = -6 and the apex at z = -4, so a ray along the
        // axis passes through the apex and hits the base cap.
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_cone(&ray, &cone).expect("ray should hit the cone base");
        assert!((hit.t - 6.0).abs() < 1e-9);
        assert!((hit.normal.z + 1.0).abs() < 1e-9);

        // An off-axis ray hits the side of the cone.
        let ray = Ray::new(Vec3::new(0.5, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_cone(&ray, &cone).expect("ray should hit the cone side");
        assert!((hit.t - 5.0).abs() < 1e-9);
        assert!(hit.normal.x > 0.0);
        assert!(hit.normal.z > 0.0);
    }

    #[test]
    fn ray_misses_cone() {
        let cone = Cone {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 1.0, 0.0],
            material: Material::matte([1.0, 0.5, 0.0]),
        };
        let ray = Ray::new(Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 0.0, -1.0));
        assert!(intersect_cone(&ray, &cone).is_none());
    }

    #[test]
    fn degenerate_box_is_never_hit() {
        let box_shape = BoxShape {
            center: [0.0, 0.0, -5.0],
            size: [2.0, 0.0, 2.0],
            material: Material::matte([1.0, 0.0, 0.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        assert!(intersect_box(&ray, &box_shape).is_none());
    }

    #[test]
    fn disk_with_zero_normal_is_never_hit() {
        let disk = Disk {
            center: [0.0, 0.0, -5.0],
            normal: [0.0, 0.0, 0.0],
            radius: 1.0,
            material: Material::matte([0.0, 1.0, 1.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        assert!(intersect_disk(&ray, &disk).is_none());
    }

    #[test]
    fn closest_hit_handles_new_shapes() {
        let box_shape = Object::Box(BoxShape {
            center: [0.0, 0.0, -5.0],
            size: [2.0, 2.0, 2.0],
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let scene = test_scene(vec![box_shape], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = closest_hit(&scene, &ray).expect("ray should hit the box");
        assert!((hit.t - 4.0).abs() < 1e-9);
    }

    #[test]
    fn closest_hit_picks_nearest_among_new_shapes() {
        let far_cylinder = Object::Cylinder(Cylinder {
            center: [0.0, 0.0, -6.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 1.0, 0.0],
            material: Material::matte([0.0, 1.0, 0.0]),
        });
        let near_disk = Object::Disk(Disk {
            center: [0.0, 0.0, -3.0],
            normal: [0.0, 0.0, 1.0],
            radius: 1.0,
            material: Material::matte([0.0, 1.0, 1.0]),
        });
        let scene = test_scene(vec![far_cylinder, near_disk], vec![]);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = closest_hit(&scene, &ray).expect("ray should hit the disk");
        assert!((hit.t - 3.0).abs() < 1e-9);
        assert_eq!(hit.material.albedo, [0.0, 1.0, 1.0]);
    }

    #[test]
    fn plane_uv_is_world_space() {
        let plane = Plane {
            point: [0.0, -1.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            material: Material::matte([1.0, 1.0, 1.0]),
        };
        let ray = Ray::new(Vec3::new(2.0, 0.0, 3.0), Vec3::new(0.0, -1.0, 0.0));
        let hit = intersect_plane(&ray, &plane).expect("ray should hit the plane");
        assert!((hit.u + 3.0).abs() < 1e-9);
        assert!((hit.v + 2.0).abs() < 1e-9);
    }

    #[test]
    fn sphere_uv_uses_spherical_coordinates() {
        let sphere = Sphere {
            center: [0.0, 0.0, 0.0],
            radius: 1.0,
            material: Material::matte([1.0, 1.0, 1.0]),
        };
        let ray = Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_sphere(&ray, &sphere).expect("ray should hit the sphere");
        assert!((hit.u - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        assert!(hit.v.abs() < 1e-9);

        let ray = Ray::new(Vec3::new(0.0, 5.0, 0.0), Vec3::new(0.0, -1.0, 0.0));
        let hit = intersect_sphere(&ray, &sphere).expect("ray should hit the sphere");
        assert!(hit.u.abs() < 1e-9);
        assert!((hit.v - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }

    #[test]
    fn box_uv_uses_face_coordinates() {
        let box_shape = BoxShape {
            center: [0.0, 0.0, -5.0],
            size: [2.0, 2.0, 2.0],
            material: Material::matte([1.0, 1.0, 1.0]),
        };
        let ray = Ray::new(Vec3::new(0.5, 0.25, 0.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_box(&ray, &box_shape).expect("ray should hit the box");
        assert!((hit.u - 0.5).abs() < 1e-9);
        assert!((hit.v - 0.25).abs() < 1e-9);
    }

    #[test]
    fn cylinder_uv_covers_side_and_cap() {
        let cylinder = Cylinder {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 1.0, 0.0],
            material: Material::matte([1.0, 1.0, 1.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_cylinder(&ray, &cylinder).expect("ray should hit the side");
        assert!((hit.u - std::f64::consts::PI).abs() < 1e-9);
        assert!(hit.v.abs() < 1e-9);

        let ray = Ray::new(Vec3::new(0.0, 5.0, -5.0), Vec3::new(0.0, -1.0, 0.0));
        let hit = intersect_cylinder(&ray, &cylinder).expect("ray should hit the cap");
        assert!(hit.u.abs() < 1e-9);
        assert!(hit.v.abs() < 1e-9);
    }

    #[test]
    fn cone_uv_covers_side_and_base() {
        let cone = Cone {
            center: [0.0, 0.0, -5.0],
            radius: 1.0,
            height: 2.0,
            axis: [0.0, 1.0, 0.0],
            material: Material::matte([1.0, 1.0, 1.0]),
        };
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_cone(&ray, &cone).expect("ray should hit the side");
        assert!((hit.u - std::f64::consts::PI).abs() < 1e-9);
        assert!((hit.v - 1.0).abs() < 1e-9);

        let ray = Ray::new(Vec3::new(0.0, -5.0, -5.0), Vec3::new(0.0, 1.0, 0.0));
        let hit = intersect_cone(&ray, &cone).expect("ray should hit the base");
        assert!(hit.u.abs() < 1e-9);
        assert!(hit.v.abs() < 1e-9);
    }

    #[test]
    fn disk_uv_is_planar() {
        let disk = Disk {
            center: [0.0, 0.0, -5.0],
            normal: [0.0, 0.0, 1.0],
            radius: 1.0,
            material: Material::matte([1.0, 1.0, 1.0]),
        };
        let ray = Ray::new(Vec3::new(0.25, 0.5, 0.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = intersect_disk(&ray, &disk).expect("ray should hit the disk");
        assert!((hit.u - 0.5).abs() < 1e-9);
        assert!((hit.v + 0.25).abs() < 1e-9);
    }

    #[test]
    fn translated_sphere_is_hit_at_its_world_position() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, 0.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let transform = Transform {
            translate: [0.0, 0.0, -5.0],
            ..Transform::default()
        };
        let object = Object::Transformed(TransformedObject::new(transform, sphere));
        let scene = test_scene(vec![object], Vec::new());
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = closest_hit(&scene, &ray).expect("ray should hit the translated sphere");
        assert!((hit.t - 4.0).abs() < 1e-9);
        assert!((hit.point.z + 4.0).abs() < 1e-9);
        assert!((hit.normal.z - 1.0).abs() < 1e-9);
    }

    #[test]
    fn rotated_box_is_hit_where_expected() {
        let box_shape = Object::Box(BoxShape {
            center: [0.0, 0.0, 0.0],
            size: [2.0, 2.0, 2.0],
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let transform = Transform {
            rotate: [0.0, 45.0, 0.0],
            ..Transform::default()
        };
        let object = Object::Transformed(TransformedObject::new(transform, box_shape));
        let scene = test_scene(vec![object], Vec::new());
        let ray = Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = closest_hit(&scene, &ray).expect("ray should hit the rotated box");
        assert!((hit.t - (5.0 - 2.0_f64.sqrt())).abs() < 1e-9);
    }

    #[test]
    fn group_picks_the_nearest_child() {
        let near = Object::Sphere(Sphere {
            center: [0.0, 0.0, -3.0],
            radius: 0.5,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let far = Object::Sphere(Sphere {
            center: [0.0, 0.0, -6.0],
            radius: 0.5,
            material: Material::matte([0.0, 1.0, 0.0]),
        });
        let group = Object::Group(Group {
            objects: vec![far, near],
        });
        let scene = test_scene(vec![group], Vec::new());
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = closest_hit(&scene, &ray).expect("ray should hit the group");
        assert!((hit.t - 2.5).abs() < 1e-9);
    }

    #[test]
    fn non_uniform_scale_turns_a_sphere_into_an_ellipsoid() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, 0.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let transform = Transform {
            scale: [2.0, 1.0, 1.0],
            ..Transform::default()
        };
        let object = Object::Transformed(TransformedObject::new(transform, sphere));
        let scene = test_scene(vec![object], Vec::new());

        let ray = Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = closest_hit(&scene, &ray).expect("ray should hit the ellipsoid");
        assert!((hit.t - 4.0).abs() < 1e-9);

        let ray = Ray::new(Vec3::new(5.0, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0));
        let hit = closest_hit(&scene, &ray).expect("ray should hit the ellipsoid");
        assert!((hit.t - 3.0).abs() < 1e-9);
    }

    #[test]
    fn nested_transforms_compose() {
        let sphere = Object::Sphere(Sphere {
            center: [0.0, 0.0, 0.0],
            radius: 1.0,
            material: Material::matte([1.0, 0.0, 0.0]),
        });
        let inner = Object::Transformed(TransformedObject::new(
            Transform {
                translate: [0.0, 0.0, -5.0],
                ..Transform::default()
            },
            sphere,
        ));
        let outer = Object::Transformed(TransformedObject::new(
            Transform {
                translate: [1.0, 0.0, 0.0],
                ..Transform::default()
            },
            inner,
        ));
        let scene = test_scene(vec![outer], Vec::new());
        let ray = Ray::new(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0));
        let hit = closest_hit(&scene, &ray).expect("ray should hit the nested sphere");
        assert!((hit.t - 4.0).abs() < 1e-9);
        assert!((hit.point.x - 1.0).abs() < 1e-9);
    }
}
