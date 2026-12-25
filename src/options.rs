//! Which rendering features to enable.

use std::fmt;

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
    /// Trace reflected rays.
    pub reflections: bool,
    /// Gamma
    pub gamma: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            diffuse: true,
            shadows: true,
            soft_shadows: true,
            reflections: true,
            gamma: true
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
    /// - `5`: + gamma correction
    pub fn from_quality(level: u8) -> Self {
        Self {
            diffuse: level >= 1,
            shadows: level >= 2,
            soft_shadows: level >= 3,
            reflections: level >= 4,
            gamma: level >= 5,
        }
    }
}

impl fmt::Display for RenderOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "diffuse={}, shadows={}, soft_shadows={}, reflections={}, gamma={}",
            self.diffuse, self.shadows, self.soft_shadows, self.reflections, self.gamma
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_levels_are_cumulative() {
        let q0 = RenderOptions::from_quality(0);
        assert!(!q0.diffuse && !q0.shadows && !q0.soft_shadows && !q0.reflections && !q0.gamma);

        let q1 = RenderOptions::from_quality(1);
        assert!(q1.diffuse && !q1.shadows && !q1.soft_shadows && !q1.reflections && !q1.gamma);

        let q2 = RenderOptions::from_quality(2);
        assert!(q2.diffuse && q2.shadows && !q2.soft_shadows && !q2.reflections && !q2.gamma);

        let q3 = RenderOptions::from_quality(3);
        assert!(q3.diffuse && q3.shadows && q3.soft_shadows && !q3.reflections && !q3.gamma);

        let q4 = RenderOptions::from_quality(4);
        assert!(q4.diffuse && q4.shadows && q4.soft_shadows && q4.reflections && !q4.gamma);

        let q5 = RenderOptions::from_quality(5);
        assert!(q5.diffuse && q5.shadows && q5.soft_shadows && q5.reflections && q5.gamma);

    }
}
