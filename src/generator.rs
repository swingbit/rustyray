//! Procedural object generators expanded into concrete objects at load time.
//!
//! Generators keep scene files compact: instead of listing every sphere, a
//! scene can describe a region, a count, a radius range, and a material
//! palette, and the loader expands that into ordinary [`Object`]s before
//! rendering. Expansion is deterministic for a given `seed`.

use serde::Deserialize;

use crate::material::Material;
use crate::math::Vec3;
use crate::rng::Rng;
use crate::scene::{Object, Sphere};

/// A procedural generator that expands into concrete scene objects.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Generator {
    /// Scatter spheres through a region.
    SphereScatter(SphereScatter),
}

impl Generator {
    /// Expand this generator into concrete objects.
    ///
    /// `existing` is used to avoid placing generated spheres on top of spheres
    /// that are already in the scene.
    pub fn expand(&self, existing: &[Object]) -> Vec<Object> {
        match self {
            Generator::SphereScatter(scatter) => scatter.expand(existing),
        }
    }
}

/// Parameters for scattering spheres through a region.
#[derive(Debug, Clone, Deserialize)]
pub struct SphereScatter {
    /// Region the sphere centers are sampled from.
    pub region: Region,
    /// Number of spheres to place.
    pub count: usize,
    /// Minimum and maximum sphere radius.
    pub radius: [f64; 2],
    /// Seed for the deterministic placement RNG (default `0`).
    #[serde(default)]
    pub seed: u64,
    /// Materials chosen uniformly for each sphere (default white matte).
    #[serde(default)]
    pub materials: Vec<Material>,
    /// Maximum placement attempts per sphere (default `count * 50`).
    #[serde(default)]
    pub max_attempts: Option<usize>,
}

impl SphereScatter {
    /// Place up to `count` non-overlapping spheres in the configured region.
    fn expand(&self, existing: &[Object]) -> Vec<Object> {
        let min_radius = self.radius[0].min(self.radius[1]).max(0.0);
        let max_radius = self.radius[0].max(self.radius[1]).max(0.0);
        if self.count == 0 || max_radius <= 0.0 {
            return Vec::new();
        }

        let mut rng = Rng::new(self.seed);
        let mut placed = existing_spheres(existing);
        let mut objects = Vec::with_capacity(self.count);
        let max_attempts = self.max_attempts.unwrap_or(self.count * 50).max(1);

        for _ in 0..self.count {
            let radius = min_radius + (max_radius - min_radius) * rng.next_f64();
            let material = self.pick_material(&mut rng);

            for _ in 0..max_attempts {
                let Some(center) = self.region.sample_center(&mut rng, radius) else {
                    continue;
                };
                if overlaps_any(center, radius, &placed) {
                    continue;
                }
                placed.push((center, radius));
                objects.push(Object::Sphere(Sphere {
                    center: [center.x, center.y, center.z],
                    radius,
                    material,
                }));
                break;
            }
        }

        objects
    }

    /// Pick a material uniformly from the palette, or the default material.
    fn pick_material(&self, rng: &mut Rng) -> Material {
        if self.materials.is_empty() {
            Material::default()
        } else {
            let index = (rng.next_u64() % self.materials.len() as u64) as usize;
            self.materials[index]
        }
    }
}

/// A region that sphere centers are sampled from.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Region {
    /// An axis-aligned box.
    Box(BoxRegion),
    /// A flat disk (or annulus) with spheres resting on one side.
    Disk(DiskRegion),
}

impl Region {
    /// Sample a sphere center that keeps a sphere of `radius` inside the region.
    fn sample_center(&self, rng: &mut Rng, radius: f64) -> Option<Vec3> {
        match self {
            Region::Box(region) => region.sample_center(rng, radius),
            Region::Disk(region) => region.sample_center(rng, radius),
        }
    }
}

/// An axis-aligned box region.
#[derive(Debug, Clone, Deserialize)]
pub struct BoxRegion {
    /// Center of the box.
    pub center: [f64; 3],
    /// Full extents along the X, Y, and Z axes.
    pub size: [f64; 3],
}

impl BoxRegion {
    /// Sample a center that keeps the sphere inside the box.
    fn sample_center(&self, rng: &mut Rng, radius: f64) -> Option<Vec3> {
        let center = Vec3::from_array(self.center);
        let half = Vec3::from_array(self.size) * 0.5;
        let min = center - half;
        let max = center + half;
        let lo = Vec3::new(min.x + radius, min.y + radius, min.z + radius);
        let hi = Vec3::new(max.x - radius, max.y - radius, max.z - radius);
        if lo.x > hi.x || lo.y > hi.y || lo.z > hi.z {
            return None;
        }
        Some(Vec3::new(
            lo.x + (hi.x - lo.x) * rng.next_f64(),
            lo.y + (hi.y - lo.y) * rng.next_f64(),
            lo.z + (hi.z - lo.z) * rng.next_f64(),
        ))
    }
}

/// A disk region.
///
/// Spheres rest on the side the normal points toward. `thickness` spreads
/// their centers further along the normal, which is useful for falling
/// spheres below a disk.
#[derive(Debug, Clone, Deserialize)]
pub struct DiskRegion {
    /// Center of the disk.
    pub center: [f64; 3],
    /// Disk normal (default `[0, 1, 0]`).
    #[serde(default = "default_normal")]
    pub normal: [f64; 3],
    /// Outer radius of the disk.
    pub radius: f64,
    /// Inner radius of the annulus (default `0.0`).
    #[serde(default)]
    pub inner_radius: f64,
    /// Extra distance along the normal over which sphere centers are spread
    /// (default `0.0`, meaning spheres rest on the disk).
    #[serde(default)]
    pub thickness: f64,
}

fn default_normal() -> [f64; 3] {
    [0.0, 1.0, 0.0]
}

impl DiskRegion {
    /// Sample a center on the annulus, offset along the normal by the radius.
    fn sample_center(&self, rng: &mut Rng, radius: f64) -> Option<Vec3> {
        let normal = Vec3::from_array(self.normal);
        if normal.length() < 1e-9 {
            return None;
        }
        let normal = normal.normalized();
        let (tangent, bitangent, _) = normal.orthonormal_basis();

        let inner = self.inner_radius.max(0.0) + radius;
        let outer = self.radius - radius;
        if inner > outer {
            return None;
        }

        // Uniform area sampling in the annulus.
        let u = rng.next_f64();
        let r = (inner * inner + u * (outer * outer - inner * inner)).sqrt();
        let theta = 2.0 * std::f64::consts::PI * rng.next_f64();
        let offset = tangent * (r * theta.cos()) + bitangent * (r * theta.sin());
        let height = radius + self.thickness.max(0.0) * rng.next_f64();

        Some(Vec3::from_array(self.center) + offset + normal * height)
    }
}

/// Collect the centers and radii of top-level spheres in `objects`.
///
/// Spheres inside groups or transformed objects are not considered.
fn existing_spheres(objects: &[Object]) -> Vec<(Vec3, f64)> {
    objects
        .iter()
        .filter_map(|object| match object {
            Object::Sphere(sphere) => Some((sphere.center(), sphere.radius)),
            _ => None,
        })
        .collect()
}

/// Whether a sphere at `center` with `radius` overlaps any placed sphere.
fn overlaps_any(center: Vec3, radius: f64, placed: &[(Vec3, f64)]) -> bool {
    placed.iter().any(|&(other_center, other_radius)| {
        let delta = center - other_center;
        let min_distance = radius + other_radius;
        delta.dot(delta) < min_distance * min_distance
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Material;

    fn scatter(region: Region, count: usize, radius: [f64; 2]) -> SphereScatter {
        SphereScatter {
            region,
            count,
            radius,
            seed: 1,
            materials: vec![Material::matte([1.0, 0.0, 0.0])],
            max_attempts: Some(500),
        }
    }

    #[test]
    fn box_scatter_places_non_overlapping_spheres_inside_the_box() {
        let generator = scatter(
            Region::Box(BoxRegion {
                center: [0.0, 0.0, 0.0],
                size: [2.0, 2.0, 2.0],
            }),
            20,
            [0.1, 0.2],
        );
        let objects = generator.expand(&[]);
        assert_eq!(objects.len(), 20);

        let spheres: Vec<(Vec3, f64)> = objects
            .iter()
            .map(|object| match object {
                Object::Sphere(sphere) => (sphere.center(), sphere.radius),
                _ => panic!("expected a sphere"),
            })
            .collect();

        for &(center, radius) in &spheres {
            assert!(center.x.abs() + radius <= 1.0 + 1e-9);
            assert!(center.y.abs() + radius <= 1.0 + 1e-9);
            assert!(center.z.abs() + radius <= 1.0 + 1e-9);
        }
        for (i, &(a, ra)) in spheres.iter().enumerate() {
            for &(b, rb) in &spheres[i + 1..] {
                let delta = a - b;
                assert!(delta.dot(delta) >= (ra + rb) * (ra + rb) - 1e-9);
            }
        }
    }

    #[test]
    fn scatter_avoids_existing_spheres() {
        let existing = vec![Object::Sphere(Sphere {
            center: [0.0, 0.0, 0.0],
            radius: 0.5,
            material: Material::matte([0.0, 1.0, 0.0]),
        })];
        let generator = scatter(
            Region::Box(BoxRegion {
                center: [0.0, 0.0, 0.0],
                size: [2.0, 2.0, 2.0],
            }),
            10,
            [0.1, 0.1],
        );
        let objects = generator.expand(&existing);
        for object in &objects {
            let Object::Sphere(sphere) = object else {
                panic!("expected a sphere");
            };
            let distance = sphere.center().length();
            assert!(distance >= 0.6 - 1e-9);
        }
    }

    #[test]
    fn disk_scatter_rests_spheres_on_the_disk() {
        let generator = scatter(
            Region::Disk(DiskRegion {
                center: [0.0, 1.0, 0.0],
                normal: [0.0, 1.0, 0.0],
                radius: 1.0,
                inner_radius: 0.2,
                thickness: 0.0,
            }),
            10,
            [0.1, 0.1],
        );
        let objects = generator.expand(&[]);
        assert_eq!(objects.len(), 10);
        for object in &objects {
            let Object::Sphere(sphere) = object else {
                panic!("expected a sphere");
            };
            assert!((sphere.center[1] - 1.1).abs() < 1e-9);
            let radial = (sphere.center[0] * sphere.center[0]
                + sphere.center[2] * sphere.center[2])
                .sqrt();
            assert!(radial >= 0.3 - 1e-9);
            assert!(radial <= 0.9 + 1e-9);
        }
    }

    #[test]
    fn disk_scatter_thickness_spreads_along_the_normal() {
        let generator = scatter(
            Region::Disk(DiskRegion {
                center: [0.0, 1.0, 0.0],
                normal: [0.0, -1.0, 0.0],
                radius: 1.0,
                inner_radius: 0.0,
                thickness: 0.5,
            }),
            10,
            [0.1, 0.1],
        );
        let objects = generator.expand(&[]);
        assert_eq!(objects.len(), 10);
        for object in &objects {
            let Object::Sphere(sphere) = object else {
                panic!("expected a sphere");
            };
            assert!(sphere.center[1] <= 0.9 + 1e-9);
            assert!(sphere.center[1] >= 0.4 - 1e-9);
        }
    }

    #[test]
    fn scatter_is_deterministic_for_a_seed() {
        let generator = scatter(
            Region::Box(BoxRegion {
                center: [0.0, 0.0, 0.0],
                size: [2.0, 2.0, 2.0],
            }),
            10,
            [0.1, 0.2],
        );
        let first = generator.expand(&[]);
        let second = generator.expand(&[]);
        assert_eq!(first.len(), second.len());
        for (a, b) in first.iter().zip(second.iter()) {
            let (Object::Sphere(a), Object::Sphere(b)) = (a, b) else {
                panic!("expected spheres");
            };
            assert_eq!(a.center, b.center);
            assert_eq!(a.radius, b.radius);
        }
    }
}
