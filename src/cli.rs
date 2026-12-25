//! Command-line argument parsing.

use std::path::PathBuf;

use clap::Parser;
use rustrace::options::{Feature, RenderOptions, DEFAULT_AA_SAMPLES};

/// A small ray tracer.
#[derive(Debug, Parser)]
#[command(name = "rustrace", version)]
pub struct Cli {
    /// Scene file to render
    pub scene_path: PathBuf,

    /// Output PPM file
    #[arg(default_value = "output.ppm")]
    pub output_path: PathBuf,

    /// Cumulative quality level (default: best)
    #[arg(short, long, value_name = "LEVEL")]
    pub quality: Option<u8>,

    /// Anti-aliasing samples per pixel
    #[arg(
        long,
        value_name = "N",
        default_value_t = DEFAULT_AA_SAMPLES,
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub aa_samples: u32,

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
        options.set_aa_samples(self.aa_samples);
        let disabled = [
            (self.no_diffuse, Feature::Diffuse),
            (self.no_shadow, Feature::Shadows),
            (self.no_soft_shadow, Feature::SoftShadows),
            (self.no_reflection, Feature::Reflections),
            (self.no_gamma, Feature::Gamma),
            (self.no_anti_aliasing, Feature::AntiAliasing),
        ];
        for (flag, feature) in disabled {
            if flag {
                options.disable(feature);
            }
        }
        options
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("rustrace").chain(args.iter().copied()))
    }

    #[test]
    fn defaults_to_best_quality() {
        let cli = parse(&["scene.json"]).unwrap();
        assert_eq!(cli.scene_path, PathBuf::from("scene.json"));
        assert_eq!(cli.output_path, PathBuf::from("output.ppm"));
        assert_eq!(cli.options(), RenderOptions::default());
        assert_eq!(cli.options().aa_samples(), DEFAULT_AA_SAMPLES);
    }

    #[test]
    fn aa_samples_flag_sets_sample_count() {
        let cli = parse(&["--aa-samples", "9", "scene.json"]).unwrap();
        assert_eq!(cli.options().aa_samples(), 9);
    }

    #[test]
    fn rejects_zero_aa_samples() {
        assert!(parse(&["--aa-samples", "0", "scene.json"]).is_err());
    }

    #[test]
    fn quality_level_sets_cumulative_features() {
        let cli = parse(&["-q", "0", "scene.json"]).unwrap();
        assert_eq!(cli.options(), RenderOptions::from_quality(0));

        let cli = parse(&["-q", "2", "scene.json", "out.ppm"]).unwrap();
        assert_eq!(cli.options(), RenderOptions::from_quality(2));
        assert_eq!(cli.output_path, PathBuf::from("out.ppm"));
    }

    #[test]
    fn quality_accepts_attached_and_equals_forms() {
        let attached = parse(&["-q3", "scene.json"]).unwrap();
        assert_eq!(attached.options(), RenderOptions::from_quality(3));

        let equals = parse(&["--quality=3", "scene.json"]).unwrap();
        assert_eq!(equals.options(), RenderOptions::from_quality(3));
    }

    #[test]
    fn no_flags_override_quality() {
        let cli = parse(&["-q", "2", "--no-shadow", "scene.json"]).unwrap();
        assert!(cli.options().has(Feature::Diffuse));
        assert!(!cli.options().has(Feature::Shadows));
    }

    #[test]
    fn soft_shadow_flag_overrides_quality() {
        let cli = parse(&["-q", "3", "--no-soft-shadow", "scene.json"]).unwrap();
        assert!(cli.options().has(Feature::Shadows));
        assert!(!cli.options().has(Feature::SoftShadows));
    }

    #[test]
    fn no_gamma_flag_disables_gamma() {
        let cli = parse(&["--no-gamma", "scene.json"]).unwrap();
        assert!(!cli.options().has(Feature::Gamma));
        assert!(cli.options().has(Feature::Diffuse));
    }

    #[test]
    fn no_anti_aliasing_flag_disables_anti_aliasing() {
        let cli = parse(&["--no-anti-aliasing", "scene.json"]).unwrap();
        assert!(!cli.options().has(Feature::AntiAliasing));
        assert!(cli.options().has(Feature::Gamma));
    }

    #[test]
    fn rejects_unknown_option() {
        assert!(parse(&["--bogus", "scene.json"]).is_err());
    }

    #[test]
    fn requires_a_scene_file() {
        assert!(parse(&[]).is_err());
    }
}
