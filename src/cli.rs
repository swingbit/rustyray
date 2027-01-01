//! Command-line argument parsing.

use std::path::PathBuf;

use clap::Parser;
use rustyray::options::{Feature, RenderOptions};

/// A small ray tracer.
#[derive(Debug, Parser)]
#[command(name = "rustyray", version)]
pub struct Cli {
    /// Scene file to render (optional with --serve)
    #[arg(required_unless_present = "serve")]
    pub scene_path: Option<PathBuf>,

    /// Output PPM file
    #[arg(default_value = "output.ppm")]
    pub output_path: PathBuf,

    /// Start the web interface instead of rendering to a file
    #[arg(long)]
    pub serve: bool,

    /// Port for the web interface
    #[arg(long, default_value_t = 8080)]
    pub port: u16,

    /// Cumulative quality level (default: best)
    #[arg(short, long, value_name = "LEVEL")]
    pub quality: Option<u8>,

    /// Anti-aliasing samples per pixel (default: 4)
    #[arg(
        long,
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub aa_samples: Option<u32>,

    /// Maximum recursion depth for reflected and refracted rays (default: 5)
    #[arg(
        long,
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub max_depth: Option<u32>,

    /// Disable diffuse shading
    #[arg(long)]
    pub no_diffuse: bool,

    /// Disable shadows
    #[arg(long)]
    pub no_shadow: bool,

    /// Disable soft shadows (use hard shadows)
    #[arg(long)]
    pub no_soft_shadow: bool,

    /// Disable reflections
    #[arg(long)]
    pub no_reflection: bool,

    /// Disable gamma correction
    #[arg(long)]
    pub no_gamma: bool,

    /// Disable anti-aliasing
    #[arg(long)]
    pub no_anti_aliasing: bool,

    /// Disable refraction
    #[arg(long)]
    pub no_refraction: bool,

    /// Disable depth of field
    #[arg(long)]
    pub no_depth_of_field: bool,

    /// Disable the bounding volume hierarchy
    #[arg(long)]
    pub no_bvh: bool,
}

impl Cli {
    /// Resolve the CLI flags into render options.
    ///
    /// Individual `--no-*` flags override the quality level.
    pub fn options(&self) -> RenderOptions {
        let mut options = match self.quality {
            Some(level) => RenderOptions::from_quality(level),
            None => RenderOptions::default(),
        };
        if let Some(samples) = self.aa_samples {
            options.set_aa_samples(samples);
        }
        if let Some(depth) = self.max_depth {
            options.set_max_depth(depth);
        }
        let disabled = [
            (self.no_diffuse, Feature::Diffuse),
            (self.no_shadow, Feature::Shadows),
            (self.no_soft_shadow, Feature::SoftShadows),
            (self.no_reflection, Feature::Reflections),
            (self.no_gamma, Feature::Gamma),
            (self.no_refraction, Feature::Refraction),
            (self.no_depth_of_field, Feature::DepthOfField),
        ];
        for (flag, feature) in disabled {
            if flag {
                options.disable(feature);
            }
        }
        if self.no_anti_aliasing {
            options.set_aa_samples(1);
        }
        if self.no_bvh {
            options.set_bvh(false);
        }
        options
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyray::options::DEFAULT_AA_SAMPLES;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("rustyray").chain(args.iter().copied()))
    }

    #[test]
    fn defaults_to_best_quality() {
        let cli = parse(&["scene.yaml"]).unwrap();
        assert_eq!(cli.scene_path, Some(PathBuf::from("scene.yaml")));
        assert_eq!(cli.output_path, PathBuf::from("output.ppm"));
        assert_eq!(cli.options(), RenderOptions::default());
        assert_eq!(cli.options().aa_samples(), DEFAULT_AA_SAMPLES);
    }

    #[test]
    fn serve_does_not_require_a_scene_file() {
        let cli = parse(&["--serve"]).unwrap();
        assert!(cli.serve);
        assert_eq!(cli.scene_path, None);
        assert_eq!(cli.port, 8080);
    }

    #[test]
    fn serve_accepts_a_scene_file_and_port() {
        let cli = parse(&["--serve", "--port", "9000", "scene.yaml"]).unwrap();
        assert!(cli.serve);
        assert_eq!(cli.scene_path, Some(PathBuf::from("scene.yaml")));
        assert_eq!(cli.port, 9000);
    }

    #[test]
    fn aa_samples_flag_sets_sample_count() {
        let cli = parse(&["--aa-samples", "9", "scene.yaml"]).unwrap();
        assert_eq!(cli.options().aa_samples(), 9);
        assert!(cli.options().has(Feature::AntiAliasing));
    }

    #[test]
    fn aa_samples_one_equals_no_anti_aliasing() {
        let one = parse(&["--aa-samples", "1", "scene.yaml"]).unwrap();
        let off = parse(&["--no-anti-aliasing", "scene.yaml"]).unwrap();
        assert_eq!(one.options(), off.options());
        assert!(!one.options().has(Feature::AntiAliasing));
        assert_eq!(one.options().aa_samples(), 1);
    }

    #[test]
    fn no_anti_aliasing_overrides_aa_samples() {
        let cli = parse(&["--aa-samples", "9", "--no-anti-aliasing", "scene.yaml"]).unwrap();
        assert!(!cli.options().has(Feature::AntiAliasing));
        assert_eq!(cli.options().aa_samples(), 1);
    }

    #[test]
    fn aa_samples_above_one_enables_anti_aliasing() {
        let cli = parse(&["-q", "0", "--aa-samples", "9", "scene.yaml"]).unwrap();
        assert!(cli.options().has(Feature::AntiAliasing));
        assert_eq!(cli.options().aa_samples(), 9);
    }

    #[test]
    fn rejects_zero_aa_samples() {
        assert!(parse(&["--aa-samples", "0", "scene.yaml"]).is_err());
    }

    #[test]
    fn max_depth_flag_sets_recursion_depth() {
        let cli = parse(&["--max-depth", "12", "scene.yaml"]).unwrap();
        assert_eq!(cli.options().max_depth(), 12);
    }

    #[test]
    fn rejects_zero_max_depth() {
        assert!(parse(&["--max-depth", "0", "scene.yaml"]).is_err());
    }

    #[test]
    fn quality_level_sets_cumulative_features() {
        let cli = parse(&["-q", "0", "scene.yaml"]).unwrap();
        assert_eq!(cli.options(), RenderOptions::from_quality(0));

        let cli = parse(&["-q", "2", "scene.yaml", "out.ppm"]).unwrap();
        assert_eq!(cli.options(), RenderOptions::from_quality(2));
        assert_eq!(cli.output_path, PathBuf::from("out.ppm"));
    }

    #[test]
    fn quality_accepts_attached_and_equals_forms() {
        let attached = parse(&["-q3", "scene.yaml"]).unwrap();
        assert_eq!(attached.options(), RenderOptions::from_quality(3));

        let equals = parse(&["--quality=3", "scene.yaml"]).unwrap();
        assert_eq!(equals.options(), RenderOptions::from_quality(3));
    }

    #[test]
    fn no_flags_override_quality() {
        let cli = parse(&["-q", "2", "--no-shadow", "scene.yaml"]).unwrap();
        assert!(cli.options().has(Feature::Diffuse));
        assert!(!cli.options().has(Feature::Shadows));
    }

    #[test]
    fn soft_shadow_flag_overrides_quality() {
        let cli = parse(&["-q", "3", "--no-soft-shadow", "scene.yaml"]).unwrap();
        assert!(cli.options().has(Feature::Shadows));
        assert!(!cli.options().has(Feature::SoftShadows));
    }

    #[test]
    fn no_gamma_flag_disables_gamma() {
        let cli = parse(&["--no-gamma", "scene.yaml"]).unwrap();
        assert!(!cli.options().has(Feature::Gamma));
        assert!(cli.options().has(Feature::Diffuse));
    }

    #[test]
    fn no_anti_aliasing_flag_disables_anti_aliasing() {
        let cli = parse(&["--no-anti-aliasing", "scene.yaml"]).unwrap();
        assert!(!cli.options().has(Feature::AntiAliasing));
        assert_eq!(cli.options().aa_samples(), 1);
        assert!(cli.options().has(Feature::Gamma));
    }

    #[test]
    fn no_refraction_flag_disables_refraction() {
        let cli = parse(&["--no-refraction", "scene.yaml"]).unwrap();
        assert!(!cli.options().has(Feature::Refraction));
        assert!(cli.options().has(Feature::Reflections));
    }

    #[test]
    fn no_depth_of_field_flag_disables_depth_of_field() {
        let cli = parse(&["--no-depth-of-field", "scene.yaml"]).unwrap();
        assert!(!cli.options().has(Feature::DepthOfField));
        assert!(cli.options().has(Feature::Refraction));
    }

    #[test]
    fn no_bvh_flag_disables_bvh() {
        let cli = parse(&["--no-bvh", "scene.yaml"]).unwrap();
        assert!(!cli.options().bvh());
        assert!(cli.options().has(Feature::Diffuse));
    }

    #[test]
    fn rejects_unknown_option() {
        assert!(parse(&["--bogus", "scene.yaml"]).is_err());
    }

    #[test]
    fn requires_a_scene_file() {
        assert!(parse(&[]).is_err());
    }
}
