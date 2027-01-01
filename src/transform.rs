//! Affine transforms for placing and reusing objects.
//!
//! A [`Transform`] is authored in YAML as translation, Euler rotation, and
//! scale. [`Affine`] is the precomputed matrix form used during intersection:
//! rays are transformed into an object's local space, and hit points and
//! normals are transformed back.

use serde::Deserialize;

use crate::math::{Ray, Vec3};

/// A transform authored in YAML: scale, then rotate, then translate.
///
/// `rotate` holds Euler angles in degrees around the X, Y, and Z axes, applied
/// in that order (extrinsic XYZ). `scale` may be a single number for uniform
/// scaling or a `[x, y, z]` triple.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Transform {
    /// Translation applied after rotation and scaling (default `[0, 0, 0]`).
    #[serde(default)]
    pub translate: [f64; 3],
    /// Euler rotation angles in degrees around X, Y, and Z (default `[0, 0, 0]`).
    #[serde(default)]
    pub rotate: [f64; 3],
    /// Scale factors along X, Y, and Z (default `[1, 1, 1]`).
    #[serde(default = "default_scale", deserialize_with = "deserialize_scale")]
    pub scale: [f64; 3],
}

fn default_scale() -> [f64; 3] {
    [1.0, 1.0, 1.0]
}

fn deserialize_scale<'de, D>(deserializer: D) -> Result<[f64; 3], D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Scale {
        Uniform(f64),
        NonUniform([f64; 3]),
    }

    match Scale::deserialize(deserializer)? {
        Scale::Uniform(scale) => Ok([scale, scale, scale]),
        Scale::NonUniform(scale) => Ok(scale),
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translate: [0.0, 0.0, 0.0],
            rotate: [0.0, 0.0, 0.0],
            scale: default_scale(),
        }
    }
}

impl Transform {
    /// Whether this transform leaves every point unchanged.
    pub fn is_identity(&self) -> bool {
        self.translate == [0.0, 0.0, 0.0]
            && self.rotate == [0.0, 0.0, 0.0]
            && self.scale == [1.0, 1.0, 1.0]
    }

    /// Precompute the forward and inverse affine matrices.
    ///
    /// A zero scale component is treated as `1.0` so the inverse stays finite.
    pub fn to_affine(&self) -> Affine {
        let [rx, ry, rz] = self.rotate.map(f64::to_radians);
        let sx = nonzero(self.scale[0]);
        let sy = nonzero(self.scale[1]);
        let sz = nonzero(self.scale[2]);

        let (sin_x, cos_x) = rx.sin_cos();
        let (sin_y, cos_y) = ry.sin_cos();
        let (sin_z, cos_z) = rz.sin_cos();

        // R = Rz * Ry * Rx: rotate around X, then Y, then Z.
        let r = [
            [
                cos_z * cos_y,
                cos_z * sin_y * sin_x - sin_z * cos_x,
                cos_z * sin_y * cos_x + sin_z * sin_x,
            ],
            [
                sin_z * cos_y,
                sin_z * sin_y * sin_x + cos_z * cos_x,
                sin_z * sin_y * cos_x - cos_z * sin_x,
            ],
            [-sin_y, cos_y * sin_x, cos_y * cos_x],
        ];

        // M = R * S: scale each column of R by the matching scale factor.
        let m = [
            [r[0][0] * sx, r[0][1] * sy, r[0][2] * sz],
            [r[1][0] * sx, r[1][1] * sy, r[1][2] * sz],
            [r[2][0] * sx, r[2][1] * sy, r[2][2] * sz],
        ];

        // M^-1 = S^-1 * R^T.
        let inv_m = [
            [r[0][0] / sx, r[1][0] / sx, r[2][0] / sx],
            [r[0][1] / sy, r[1][1] / sy, r[2][1] / sy],
            [r[0][2] / sz, r[1][2] / sz, r[2][2] / sz],
        ];

        let t = Vec3::from_array(self.translate);
        let inv_t = mul(&inv_m, t) * -1.0;

        Affine {
            m,
            t,
            inv_m,
            inv_t,
        }
    }
}

fn nonzero(value: f64) -> f64 {
    if value.abs() < 1e-12 {
        1.0
    } else {
        value
    }
}

/// A precomputed affine transform and its inverse.
#[derive(Debug, Clone, Copy)]
pub struct Affine {
    m: [[f64; 3]; 3],
    t: Vec3,
    inv_m: [[f64; 3]; 3],
    inv_t: Vec3,
}

impl Affine {
    /// Transform a point from local space to world space.
    pub fn transform_point(&self, point: Vec3) -> Vec3 {
        mul(&self.m, point) + self.t
    }

    /// Transform a direction from local space to world space.
    pub fn transform_vector(&self, vector: Vec3) -> Vec3 {
        mul(&self.m, vector)
    }

    /// Transform a surface normal from local space to world space.
    ///
    /// Normals use the inverse transpose so they stay perpendicular to the
    /// surface under non-uniform scaling.
    pub fn transform_normal(&self, normal: Vec3) -> Vec3 {
        mul_transpose(&self.inv_m, normal).normalized()
    }

    /// Transform a world-space ray into local space.
    ///
    /// The direction is not normalized, so the ray parameter `t` is unchanged.
    pub fn inverse_ray(&self, ray: &Ray) -> Ray {
        Ray {
            origin: mul(&self.inv_m, ray.origin) + self.inv_t,
            direction: mul(&self.inv_m, ray.direction),
        }
    }
}

fn mul(m: &[[f64; 3]; 3], v: Vec3) -> Vec3 {
    Vec3::new(
        m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z,
        m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z,
        m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z,
    )
}

fn mul_transpose(m: &[[f64; 3]; 3], v: Vec3) -> Vec3 {
    Vec3::new(
        m[0][0] * v.x + m[1][0] * v.y + m[2][0] * v.z,
        m[0][1] * v.x + m[1][1] * v.y + m[2][1] * v.z,
        m[0][2] * v.x + m[1][2] * v.y + m[2][2] * v.z,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_vec(actual: Vec3, expected: Vec3) {
        assert!(
            (actual.x - expected.x).abs() < 1e-9
                && (actual.y - expected.y).abs() < 1e-9
                && (actual.z - expected.z).abs() < 1e-9,
            "{actual:?} != {expected:?}"
        );
    }

    #[test]
    fn identity_leaves_points_unchanged() {
        let affine = Transform::default().to_affine();
        assert_vec(
            affine.transform_point(Vec3::new(1.0, 2.0, 3.0)),
            Vec3::new(1.0, 2.0, 3.0),
        );
    }

    #[test]
    fn translation_moves_points() {
        let transform = Transform {
            translate: [1.0, 2.0, 3.0],
            ..Transform::default()
        };
        let affine = transform.to_affine();
        assert_vec(
            affine.transform_point(Vec3::zero()),
            Vec3::new(1.0, 2.0, 3.0),
        );
    }

    #[test]
    fn rotation_around_y_turns_x_toward_negative_z() {
        let transform = Transform {
            rotate: [0.0, 90.0, 0.0],
            ..Transform::default()
        };
        let affine = transform.to_affine();
        assert_vec(
            affine.transform_point(Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(0.0, 0.0, -1.0),
        );
    }

    #[test]
    fn scale_scales_points() {
        let transform = Transform {
            scale: [2.0, 3.0, 4.0],
            ..Transform::default()
        };
        let affine = transform.to_affine();
        assert_vec(
            affine.transform_point(Vec3::new(1.0, 1.0, 1.0)),
            Vec3::new(2.0, 3.0, 4.0),
        );
    }

    #[test]
    fn inverse_ray_preserves_t() {
        let transform = Transform {
            translate: [1.0, 2.0, 3.0],
            rotate: [10.0, 20.0, 30.0],
            scale: [2.0, 0.5, 1.5],
        };
        let affine = transform.to_affine();
        let ray = Ray::new(Vec3::zero(), Vec3::new(0.0, 0.0, -1.0));
        let local = affine.inverse_ray(&ray);
        let t = 2.5;
        assert_vec(
            affine.transform_point(local.at(t)),
            ray.at(t),
        );
    }

    #[test]
    fn normals_stay_perpendicular_under_non_uniform_scale() {
        let transform = Transform {
            scale: [2.0, 1.0, 1.0],
            ..Transform::default()
        };
        let affine = transform.to_affine();
        let normal = affine.transform_normal(Vec3::new(1.0, 1.0, 0.0));
        let tangent = affine.transform_vector(Vec3::new(1.0, -1.0, 0.0));
        assert!(normal.dot(tangent).abs() < 1e-9);
    }

    #[test]
    fn scale_accepts_uniform_and_triple_forms() {
        let uniform: Transform = serde_yaml_ng::from_str("scale: 2.0").unwrap();
        assert_eq!(uniform.scale, [2.0, 2.0, 2.0]);
        let triple: Transform = serde_yaml_ng::from_str("scale: [1.0, 2.0, 3.0]").unwrap();
        assert_eq!(triple.scale, [1.0, 2.0, 3.0]);
    }
}
