//! Minimal 3D math primitives used by the ray tracer.

use std::ops::{Add, Mul, Sub};

/// A 3D vector (also used for points and colors).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    /// X component.
    pub x: f64,
    /// Y component.
    pub y: f64,
    /// Z component.
    pub z: f64,
}

impl Vec3 {
    /// Create a vector from its components.
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// The zero vector.
    pub const fn zero() -> Self {
        Self::new(0.0, 0.0, 0.0)
    }

    /// Build a vector from a `[x, y, z]` array (as stored in the scene file).
    pub const fn from_array(a: [f64; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }

    /// Dot product of two vectors.
    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    /// Cross product of two vectors.
    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    /// Euclidean length of the vector.
    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// Return a unit-length copy of this vector.
    pub fn normalized(self) -> Self {
        let len = self.length();
        if len == 0.0 {
            self
        } else {
            self * (1.0 / len)
        }
    }

    /// Reflect this direction about a unit normal.
    pub fn reflect(self, normal: Self) -> Self {
        self - normal * (2.0 * self.dot(normal))
    }

    /// Build an orthonormal basis `(u, v, self)` for this unit vector.
    pub fn orthonormal_basis(self) -> (Self, Self, Self) {
        let helper = if self.x.abs() < 0.9 {
            Self::new(1.0, 0.0, 0.0)
        } else {
            Self::new(0.0, 1.0, 0.0)
        };
        let u = self.cross(helper).normalized();
        let v = self.cross(u).normalized();
        (u, v, self)
    }
}

impl Add for Vec3 {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;

    fn mul(self, scalar: f64) -> Self {
        Self::new(self.x * scalar, self.y * scalar, self.z * scalar)
    }
}

/// Tolerance for treating a quadratic coefficient as zero.
const QUADRATIC_EPSILON: f64 = 1e-12;

/// Solve `a t^2 + b t + c = 0`, returning up to two real roots.
pub fn quadratic_roots(a: f64, b: f64, c: f64) -> [Option<f64>; 2] {
    if a.abs() > QUADRATIC_EPSILON {
        let discriminant = b * b - 4.0 * a * c;
        if discriminant < 0.0 {
            return [None, None];
        }
        let sqrt_d = discriminant.sqrt();
        [
            Some((-b - sqrt_d) / (2.0 * a)),
            Some((-b + sqrt_d) / (2.0 * a)),
        ]
    } else if b.abs() > QUADRATIC_EPSILON {
        [Some(-c / b), None]
    } else {
        [None, None]
    }
}

/// A ray: an origin and a (unit-length) direction.
#[derive(Debug, Clone, Copy)]
pub struct Ray {
    /// Starting point of the ray.
    pub origin: Vec3,
    /// Unit-length direction of the ray.
    pub direction: Vec3,
}

impl Ray {
    /// Create a ray, normalizing `direction`.
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            origin,
            direction: direction.normalized(),
        }
    }

    /// The point at distance `t` along the ray.
    pub fn at(self, t: f64) -> Vec3 {
        self.origin + self.direction * t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadratic_roots_solves_quadratics() {
        let roots = quadratic_roots(1.0, -3.0, 2.0);
        let mut values: Vec<f64> = roots.into_iter().flatten().collect();
        values.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(values.len(), 2);
        assert!((values[0] - 1.0).abs() < 1e-9);
        assert!((values[1] - 2.0).abs() < 1e-9);

        let linear = quadratic_roots(0.0, 2.0, -4.0);
        assert!((linear[0].unwrap() - 2.0).abs() < 1e-9);
        assert!(linear[1].is_none());

        assert_eq!(quadratic_roots(1.0, 0.0, 1.0), [None, None]);
        assert_eq!(quadratic_roots(0.0, 0.0, 1.0), [None, None]);
    }

    #[test]
    fn orthonormal_basis_is_orthonormal() {
        for axis in [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 2.0, 3.0).normalized(),
        ] {
            let (u, v, w) = axis.orthonormal_basis();
            assert!((u.length() - 1.0).abs() < 1e-9);
            assert!((v.length() - 1.0).abs() < 1e-9);
            assert!((w.length() - 1.0).abs() < 1e-9);
            assert!(u.dot(v).abs() < 1e-9);
            assert!(u.dot(w).abs() < 1e-9);
            assert!(v.dot(w).abs() < 1e-9);
            assert!((u.cross(v) - w).length() < 1e-9);
        }
    }
}
