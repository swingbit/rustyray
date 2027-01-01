//! Bounding volume hierarchy for accelerating ray–object intersection.
//!
//! The BVH is built once per render from the scene's objects. Each node stores
//! an axis-aligned bounding box; leaves hold a small range of object indices.
//! Infinite objects (planes) are kept in a separate list and tested on every
//! ray.

use std::cmp::Ordering;

use crate::intersect::{closest_hit as linear_closest_hit, intersect_object, Hit};
use crate::math::{Ray, Vec3};
use crate::scene::{BoxShape, Cone, Cylinder, Disk, Object, Scene, Sphere};
use crate::transform::Affine;

/// Maximum number of objects in a leaf node.
const LEAF_SIZE: usize = 4;

/// Maximum traversal stack depth.
const STACK_SIZE: usize = 64;

/// An axis-aligned bounding box.
#[derive(Debug, Clone, Copy)]
pub struct Aabb {
    /// Minimum corner.
    pub min: Vec3,
    /// Maximum corner.
    pub max: Vec3,
}

impl Aabb {
    /// An empty box that contains no points.
    pub fn empty() -> Self {
        Self {
            min: Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
            max: Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
        }
    }

    /// The smallest box containing both `self` and `other`.
    pub fn union(self, other: Self) -> Self {
        Self {
            min: Vec3::new(
                self.min.x.min(other.min.x),
                self.min.y.min(other.min.y),
                self.min.z.min(other.min.z),
            ),
            max: Vec3::new(
                self.max.x.max(other.max.x),
                self.max.y.max(other.max.y),
                self.max.z.max(other.max.z),
            ),
        }
    }

    /// Expand the box to include `point`.
    pub fn expand_point(&mut self, point: Vec3) {
        self.min = Vec3::new(
            self.min.x.min(point.x),
            self.min.y.min(point.y),
            self.min.z.min(point.z),
        );
        self.max = Vec3::new(
            self.max.x.max(point.x),
            self.max.y.max(point.y),
            self.max.z.max(point.z),
        );
    }

    /// The center of the box.
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// The size of the box along each axis.
    pub fn extent(&self) -> Vec3 {
        self.max - self.min
    }

    /// Transform the box by `affine`, returning the AABB of its corners.
    pub fn transform(&self, affine: &Affine) -> Self {
        let mut result = Self::empty();
        for &x in &[self.min.x, self.max.x] {
            for &y in &[self.min.y, self.max.y] {
                for &z in &[self.min.z, self.max.z] {
                    result.expand_point(affine.transform_point(Vec3::new(x, y, z)));
                }
            }
        }
        result
    }

    /// The entry distance of `ray` into the box, if it hits within `t_max`.
    ///
    /// Returns `Some(0.0)` when the ray origin is inside the box.
    pub fn intersect_ray(&self, ray: &Ray, t_max: f64) -> Option<f64> {
        let mut t_min: f64 = 0.0;
        let mut t_max = t_max;
        let origins = [ray.origin.x, ray.origin.y, ray.origin.z];
        let directions = [ray.direction.x, ray.direction.y, ray.direction.z];
        let mins = [self.min.x, self.min.y, self.min.z];
        let maxs = [self.max.x, self.max.y, self.max.z];

        for axis in 0..3 {
            if directions[axis].abs() < 1e-12 {
                if origins[axis] < mins[axis] || origins[axis] > maxs[axis] {
                    return None;
                }
                continue;
            }
            let inv = 1.0 / directions[axis];
            let mut t1 = (mins[axis] - origins[axis]) * inv;
            let mut t2 = (maxs[axis] - origins[axis]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_min = t_min.max(t1);
            t_max = t_max.min(t2);
            if t_min > t_max {
                return None;
            }
        }
        Some(t_min)
    }
}

/// A bounding volume hierarchy over a scene's finite objects.
pub struct Bvh {
    nodes: Vec<Node>,
    indices: Vec<usize>,
    infinite: Vec<usize>,
    root: Option<usize>,
}

enum Node {
    Leaf {
        aabb: Aabb,
        start: usize,
        count: usize,
    },
    Internal {
        aabb: Aabb,
        left: usize,
        right: usize,
    },
}

impl Node {
    fn aabb(&self) -> &Aabb {
        match self {
            Node::Leaf { aabb, .. } => aabb,
            Node::Internal { aabb, .. } => aabb,
        }
    }
}

impl Bvh {
    /// Build a BVH over `objects`.
    pub fn build(objects: &[Object]) -> Self {
        let aabbs: Vec<Option<Aabb>> = objects.iter().map(object_aabb).collect();
        let mut indices = Vec::new();
        let mut infinite = Vec::new();
        for (index, aabb) in aabbs.iter().enumerate() {
            if aabb.is_some() {
                indices.push(index);
            } else {
                infinite.push(index);
            }
        }

        let mut nodes = Vec::new();
        let root = if indices.is_empty() {
            None
        } else {
            let end = indices.len();
            Some(build_node(&mut indices, 0, end, &aabbs, &mut nodes))
        };

        Self {
            nodes,
            indices,
            infinite,
            root,
        }
    }

    /// Find the nearest object hit by `ray` within `t_max`.
    pub fn closest_hit(&self, scene: &Scene, ray: &Ray, t_max: f64) -> Option<Hit> {
        let mut closest: Option<Hit> = None;
        let mut best_t = t_max;

        for &index in &self.infinite {
            if let Some(hit) = intersect_object(&scene.objects[index], ray) {
                if hit.t < best_t {
                    best_t = hit.t;
                    closest = Some(hit);
                }
            }
        }

        let Some(root) = self.root else {
            return closest;
        };
        let Some(root_t) = self.nodes[root].aabb().intersect_ray(ray, best_t) else {
            return closest;
        };

        let mut stack = [(0usize, 0.0f64); STACK_SIZE];
        let mut stack_len = 0;
        push(&mut stack, &mut stack_len, (root, root_t));

        while stack_len > 0 {
            stack_len -= 1;
            let (node_index, entry_t) = stack[stack_len];
            if entry_t >= best_t {
                continue;
            }
            match &self.nodes[node_index] {
                Node::Leaf { start, count, .. } => {
                    for &index in &self.indices[*start..*start + *count] {
                        if let Some(hit) = intersect_object(&scene.objects[index], ray) {
                            if hit.t < best_t {
                                best_t = hit.t;
                                closest = Some(hit);
                            }
                        }
                    }
                }
                Node::Internal { left, right, .. } => {
                    let left_t = self.nodes[*left].aabb().intersect_ray(ray, best_t);
                    let right_t = self.nodes[*right].aabb().intersect_ray(ray, best_t);
                    match (left_t, right_t) {
                        (Some(lt), Some(rt)) => {
                            if lt <= rt {
                                push(&mut stack, &mut stack_len, (*right, rt));
                                push(&mut stack, &mut stack_len, (*left, lt));
                            } else {
                                push(&mut stack, &mut stack_len, (*left, lt));
                                push(&mut stack, &mut stack_len, (*right, rt));
                            }
                        }
                        (Some(lt), None) => push(&mut stack, &mut stack_len, (*left, lt)),
                        (None, Some(rt)) => push(&mut stack, &mut stack_len, (*right, rt)),
                        (None, None) => {}
                    }
                }
            }
        }

        closest
    }
}

/// Find the nearest object hit by `ray`, using the BVH when available.
pub fn closest_hit(scene: &Scene, bvh: Option<&Bvh>, ray: &Ray, t_max: f64) -> Option<Hit> {
    match bvh {
        Some(bvh) => bvh.closest_hit(scene, ray, t_max),
        None => linear_closest_hit(scene, ray),
    }
}

fn push(stack: &mut [(usize, f64); STACK_SIZE], len: &mut usize, value: (usize, f64)) {
    debug_assert!(*len < STACK_SIZE, "BVH traversal stack overflow");
    stack[*len] = value;
    *len += 1;
}

fn build_node(
    indices: &mut [usize],
    start: usize,
    end: usize,
    aabbs: &[Option<Aabb>],
    nodes: &mut Vec<Node>,
) -> usize {
    let mut aabb = Aabb::empty();
    for &index in &indices[start..end] {
        aabb = aabb.union(aabbs[index].expect("finite object has an AABB"));
    }

    if end - start <= LEAF_SIZE {
        let node_index = nodes.len();
        nodes.push(Node::Leaf {
            aabb,
            start,
            count: end - start,
        });
        return node_index;
    }

    let mut centroid_min = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut centroid_max = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &index in &indices[start..end] {
        let center = aabbs[index].expect("finite object has an AABB").center();
        centroid_min = Vec3::new(
            centroid_min.x.min(center.x),
            centroid_min.y.min(center.y),
            centroid_min.z.min(center.z),
        );
        centroid_max = Vec3::new(
            centroid_max.x.max(center.x),
            centroid_max.y.max(center.y),
            centroid_max.z.max(center.z),
        );
    }
    let extent = centroid_max - centroid_min;
    let axis = if extent.x >= extent.y && extent.x >= extent.z {
        0
    } else if extent.y >= extent.z {
        1
    } else {
        2
    };

    let mid = (start + end) / 2;
    indices[start..end].select_nth_unstable_by(mid - start, |&a, &b| {
        let ca = component(aabbs[a].expect("finite object has an AABB").center(), axis);
        let cb = component(aabbs[b].expect("finite object has an AABB").center(), axis);
        ca.partial_cmp(&cb).unwrap_or(Ordering::Equal)
    });

    let left = build_node(indices, start, mid, aabbs, nodes);
    let right = build_node(indices, mid, end, aabbs, nodes);
    let node_index = nodes.len();
    nodes.push(Node::Internal { aabb, left, right });
    node_index
}

fn component(v: Vec3, axis: usize) -> f64 {
    match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

/// The world-space AABB of `object`, or `None` if it is unbounded.
fn object_aabb(object: &Object) -> Option<Aabb> {
    match object {
        Object::Sphere(sphere) => Some(sphere_aabb(sphere)),
        Object::Plane(_) => None,
        Object::Box(box_shape) => Some(box_aabb(box_shape)),
        Object::Cylinder(cylinder) => Some(cylinder_aabb(cylinder)),
        Object::Cone(cone) => Some(cone_aabb(cone)),
        Object::Disk(disk) => Some(disk_aabb(disk)),
        Object::Transformed(transformed) => {
            let inner = object_aabb(&transformed.object)?;
            Some(inner.transform(&transformed.affine))
        }
        Object::Group(group) => {
            let mut aabb = Aabb::empty();
            for child in &group.objects {
                aabb = aabb.union(object_aabb(child)?);
            }
            Some(aabb)
        }
        Object::Instance(_) => None,
    }
}

fn sphere_aabb(sphere: &Sphere) -> Aabb {
    let center = sphere.center();
    let radius = sphere.radius.abs();
    let half = Vec3::new(radius, radius, radius);
    Aabb {
        min: center - half,
        max: center + half,
    }
}

fn box_aabb(box_shape: &BoxShape) -> Aabb {
    let center = box_shape.center();
    let half = Vec3::new(
        box_shape.size[0].abs() * 0.5,
        box_shape.size[1].abs() * 0.5,
        box_shape.size[2].abs() * 0.5,
    );
    Aabb {
        min: center - half,
        max: center + half,
    }
}

fn cylinder_aabb(cylinder: &Cylinder) -> Aabb {
    let center = cylinder.center();
    let axis = cylinder.axis().normalized();
    let half_height = cylinder.height.abs() * 0.5;
    let radius = cylinder.radius.abs();
    let half = Vec3::new(
        half_height * axis.x.abs() + radius * (1.0 - axis.x * axis.x).max(0.0).sqrt(),
        half_height * axis.y.abs() + radius * (1.0 - axis.y * axis.y).max(0.0).sqrt(),
        half_height * axis.z.abs() + radius * (1.0 - axis.z * axis.z).max(0.0).sqrt(),
    );
    Aabb {
        min: center - half,
        max: center + half,
    }
}

fn cone_aabb(cone: &Cone) -> Aabb {
    let center = cone.center();
    let axis = cone.axis().normalized();
    let half_height = cone.height.abs() * 0.5;
    let base_center = center - axis * half_height;
    let apex = center + axis * half_height;
    let radius = cone.radius.abs();
    let base_half = Vec3::new(
        radius * (1.0 - axis.x * axis.x).max(0.0).sqrt(),
        radius * (1.0 - axis.y * axis.y).max(0.0).sqrt(),
        radius * (1.0 - axis.z * axis.z).max(0.0).sqrt(),
    );
    let mut aabb = Aabb {
        min: base_center - base_half,
        max: base_center + base_half,
    };
    aabb.expand_point(apex);
    aabb
}

fn disk_aabb(disk: &Disk) -> Aabb {
    let center = disk.center();
    let normal = disk.normal().normalized();
    let radius = disk.radius.abs();
    let half = Vec3::new(
        radius * (1.0 - normal.x * normal.x).max(0.0).sqrt(),
        radius * (1.0 - normal.y * normal.y).max(0.0).sqrt(),
        radius * (1.0 - normal.z * normal.z).max(0.0).sqrt(),
    );
    Aabb {
        min: center - half,
        max: center + half,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Material;
    use crate::scene::{Group, Plane, Sphere, TransformedObject};
    use crate::test_util::test_scene;
    use crate::transform::Transform;

    fn sphere(center: [f64; 3], radius: f64) -> Object {
        Object::Sphere(Sphere {
            center,
            radius,
            material: Material::matte([1.0, 0.0, 0.0]),
        })
    }

    #[test]
    fn aabb_intersects_ray() {
        let aabb = Aabb {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(1.0, 1.0, 1.0),
        };
        let ray = Ray::new(Vec3::new(-1.0, 0.5, 0.5), Vec3::new(1.0, 0.0, 0.0));
        assert!((aabb.intersect_ray(&ray, f64::INFINITY).unwrap() - 1.0).abs() < 1e-9);

        let ray = Ray::new(Vec3::new(2.0, 0.5, 0.5), Vec3::new(1.0, 0.0, 0.0));
        assert!(aabb.intersect_ray(&ray, f64::INFINITY).is_none());

        let ray = Ray::new(Vec3::new(0.5, 0.5, 0.5), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(aabb.intersect_ray(&ray, f64::INFINITY), Some(0.0));
    }

    #[test]
    fn bvh_matches_linear_scan() {
        let objects = vec![
            sphere([0.0, 0.0, -3.0], 0.5),
            sphere([1.0, 0.0, -4.0], 0.5),
            sphere([-1.0, 0.0, -5.0], 0.5),
            sphere([0.0, 1.0, -6.0], 0.5),
        ];
        let scene = test_scene(objects, Vec::new());
        let bvh = Bvh::build(&scene.objects);
        let rays = [
            Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0)),
            Ray::new(Vec3::zero(), Vec3::new(0.2, 0.0, -1.0)),
            Ray::new(Vec3::zero(), Vec3::new(0.0, 0.2, -1.0)),
            Ray::new(Vec3::zero(), Vec3::new(0.0, 1.0, 0.0)),
        ];
        for ray in rays {
            let linear = linear_closest_hit(&scene, &ray);
            let accelerated = bvh.closest_hit(&scene, &ray, f64::INFINITY);
            match (linear, accelerated) {
                (Some(a), Some(b)) => assert!((a.t - b.t).abs() < 1e-9),
                (None, None) => {}
                _ => panic!("BVH and linear scan disagree"),
            }
        }
    }

    #[test]
    fn bvh_handles_transformed_objects() {
        let sphere = sphere([0.0, 0.0, 0.0], 1.0);
        let transform = Transform {
            translate: [0.0, 0.0, -5.0],
            ..Transform::default()
        };
        let object = Object::Transformed(TransformedObject::new(transform, sphere));
        let scene = test_scene(vec![object], Vec::new());
        let bvh = Bvh::build(&scene.objects);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = bvh
            .closest_hit(&scene, &ray, f64::INFINITY)
            .expect("ray should hit");
        assert!((hit.t - 4.0).abs() < 1e-9);
    }

    #[test]
    fn bvh_handles_groups() {
        let group = Object::Group(Group {
            objects: vec![sphere([0.0, 0.0, -3.0], 0.5), sphere([0.0, 0.0, -6.0], 0.5)],
        });
        let scene = test_scene(vec![group], Vec::new());
        let bvh = Bvh::build(&scene.objects);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let hit = bvh
            .closest_hit(&scene, &ray, f64::INFINITY)
            .expect("ray should hit");
        assert!((hit.t - 2.5).abs() < 1e-9);
    }

    #[test]
    fn bvh_keeps_planes_in_the_infinite_list() {
        let plane = Object::Plane(Plane {
            point: [0.0, -1.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            material: Material::matte([0.0, 1.0, 0.0]),
        });
        let scene = test_scene(vec![plane, sphere([0.0, 0.0, -3.0], 0.5)], Vec::new());
        let bvh = Bvh::build(&scene.objects);
        assert_eq!(bvh.infinite.len(), 1);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, -1.0, 0.0));
        let hit = bvh
            .closest_hit(&scene, &ray, f64::INFINITY)
            .expect("ray should hit the plane");
        assert!((hit.t - 1.0).abs() < 1e-9);
    }

    #[test]
    fn bvh_respects_t_max() {
        let scene = test_scene(vec![sphere([0.0, 0.0, -5.0], 1.0)], Vec::new());
        let bvh = Bvh::build(&scene.objects);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        assert!(bvh.closest_hit(&scene, &ray, 3.0).is_none());
        assert!(bvh.closest_hit(&scene, &ray, 6.0).is_some());
    }

    #[test]
    fn bvh_handles_empty_scene() {
        let scene = test_scene(Vec::new(), Vec::new());
        let bvh = Bvh::build(&scene.objects);
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        assert!(bvh.closest_hit(&scene, &ray, f64::INFINITY).is_none());
    }
}
