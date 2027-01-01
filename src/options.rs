//! Which rendering features to enable.

use std::fmt;

/// Default number of anti-aliasing samples per pixel.
pub const DEFAULT_AA_SAMPLES: u32 = 4;

/// Default maximum recursion depth for reflected and refracted rays.
pub const DEFAULT_MAX_DEPTH: u32 = 5;

/// A single rendering feature that can be toggled on or off.
///
/// Variants are ordered by quality level: the level of a feature is its
/// discriminant plus one, so `Diffuse` is level 1 and `DepthOfField` is level 8.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// Lambertian diffuse shading from scene lights.
    Diffuse,
    /// Hard shadow rays that block light.
    Shadows,
    /// Area-light sampling for soft shadows.
    SoftShadows,
    /// Mirror-like reflection rays.
    Reflections,
    /// Transmission and refraction through transparent surfaces.
    Refraction,
    /// sRGB gamma encoding of the output image.
    Gamma,
    /// Multiple jittered samples per pixel.
    AntiAliasing,
    /// Lens sampling for depth of field.
    DepthOfField,
}

impl Feature {
    /// Every feature, in quality-level order.
    pub const ALL: [Feature; 8] = [
        Feature::Diffuse,
        Feature::Shadows,
        Feature::SoftShadows,
        Feature::Reflections,
        Feature::Refraction,
        Feature::Gamma,
        Feature::AntiAliasing,
        Feature::DepthOfField,
    ];

    /// The quality level at which this feature is enabled.
    pub const fn level(self) -> u8 {
        self as u8 + 1
    }

    /// The name used in `Display` output.
    pub const fn name(self) -> &'static str {
        match self {
            Feature::Diffuse => "diffuse",
            Feature::Shadows => "shadows",
            Feature::SoftShadows => "soft_shadows",
            Feature::Reflections => "reflections",
            Feature::Refraction => "refraction",
            Feature::Gamma => "gamma",
            Feature::AntiAliasing => "anti_aliasing",
            Feature::DepthOfField => "depth_of_field",
        }
    }
}

/// Which rendering features to enable.
///
/// The default enables every feature (best quality). Individual features can
/// be turned off, or a cumulative quality level can be selected with
/// [`RenderOptions::from_quality`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderOptions {
    enabled: u8,
    aa_samples: u32,
    max_depth: u32,
    bvh: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self::from_quality(u8::MAX)
    }
}

impl RenderOptions {
    /// Build options from a cumulative quality level.
    ///
    /// Level `n` enables every feature whose [`Feature::level`] is at most `n`.
    pub fn from_quality(level: u8) -> Self {
        let mut enabled = 0;
        for feature in Feature::ALL {
            if level >= feature.level() {
                enabled |= 1 << feature as u8;
            }
        }
        Self {
            enabled,
            aa_samples: DEFAULT_AA_SAMPLES,
            max_depth: DEFAULT_MAX_DEPTH,
            bvh: true,
        }
    }

    /// Whether `feature` is enabled.
    pub fn has(self, feature: Feature) -> bool {
        self.enabled & (1 << feature as u8) != 0
    }

    /// Enable or disable `feature`.
    pub fn set(&mut self, feature: Feature, enabled: bool) {
        let bit = 1 << feature as u8;
        if enabled {
            self.enabled |= bit;
        } else {
            self.enabled &= !bit;
        }
    }

    /// Disable `feature`.
    pub fn disable(&mut self, feature: Feature) {
        self.set(feature, false);
    }

    /// Number of anti-aliasing samples per pixel.
    pub fn aa_samples(self) -> u32 {
        self.aa_samples
    }

    /// Set the number of anti-aliasing samples per pixel (at least 1).
    ///
    /// One sample disables anti-aliasing; more than one enables it.
    pub fn set_aa_samples(&mut self, samples: u32) {
        self.aa_samples = samples.max(1);
        self.set(Feature::AntiAliasing, self.aa_samples > 1);
    }

    /// Maximum recursion depth for reflected and refracted rays.
    pub fn max_depth(self) -> u32 {
        self.max_depth
    }

    /// Set the maximum recursion depth for reflected and refracted rays.
    ///
    /// The depth is clamped to at least 1. Higher values allow more nested
    /// transparent surfaces to be traversed.
    pub fn set_max_depth(&mut self, depth: u32) {
        self.max_depth = depth.max(1);
    }

    /// Whether the bounding volume hierarchy is used for intersection.
    pub fn bvh(self) -> bool {
        self.bvh
    }

    /// Enable or disable the bounding volume hierarchy.
    pub fn set_bvh(&mut self, enabled: bool) {
        self.bvh = enabled;
    }
}

impl fmt::Display for RenderOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, feature) in Feature::ALL.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{}={}", feature.name(), self.has(*feature))?;
        }
        write!(
            f,
            ", aa_samples={}, max_depth={}, bvh={}",
            self.aa_samples, self.max_depth, self.bvh
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_levels_are_cumulative() {
        for level in 0..=Feature::ALL.len() as u8 {
            let options = RenderOptions::from_quality(level);
            for feature in Feature::ALL {
                assert_eq!(
                    options.has(feature),
                    level >= feature.level(),
                    "feature {} at quality {level}",
                    feature.name()
                );
            }
        }
    }

    #[test]
    fn default_enables_every_feature() {
        let options = RenderOptions::default();
        for feature in Feature::ALL {
            assert!(
                options.has(feature),
                "feature {} should be enabled",
                feature.name()
            );
        }
    }

    #[test]
    fn disable_turns_a_feature_off() {
        let mut options = RenderOptions::default();
        options.disable(Feature::Shadows);
        assert!(!options.has(Feature::Shadows));
        assert!(options.has(Feature::Diffuse));
    }

    #[test]
    fn bvh_defaults_on_and_can_be_disabled() {
        let mut options = RenderOptions::default();
        assert!(options.bvh());
        options.set_bvh(false);
        assert!(!options.bvh());
    }

    #[test]
    fn max_depth_defaults_and_clamps() {
        let mut options = RenderOptions::default();
        assert_eq!(options.max_depth(), DEFAULT_MAX_DEPTH);

        options.set_max_depth(12);
        assert_eq!(options.max_depth(), 12);

        options.set_max_depth(0);
        assert_eq!(options.max_depth(), 1);
    }

    #[test]
    fn aa_samples_control_anti_aliasing() {
        let mut options = RenderOptions::default();
        assert_eq!(options.aa_samples(), DEFAULT_AA_SAMPLES);
        assert!(options.has(Feature::AntiAliasing));

        options.set_aa_samples(1);
        assert_eq!(options.aa_samples(), 1);
        assert!(!options.has(Feature::AntiAliasing));

        options.set_aa_samples(9);
        assert_eq!(options.aa_samples(), 9);
        assert!(options.has(Feature::AntiAliasing));

        options.set_aa_samples(0);
        assert_eq!(options.aa_samples(), 1);
        assert!(!options.has(Feature::AntiAliasing));
    }
}
