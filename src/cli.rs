//! Command-line argument parsing.

use std::path::PathBuf;

use clap::Parser;
use rustrace::options::RenderOptions;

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
        if self.no_diffuse {
            options.diffuse = false;
        }
        if self.no_shadow {
            options.shadows = false;
        }
        if self.no_soft_shadow {
            options.soft_shadows = false;
        }
        if self.no_reflection {
            options.reflections = false;
        }
        if self.no_gamma {
            options.gamma = false;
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
        assert!(cli.options().diffuse);
        assert!(!cli.options().shadows);
    }

    #[test]
    fn soft_shadow_flag_overrides_quality() {
        let cli = parse(&["-q", "3", "--no-soft-shadow", "scene.json"]).unwrap();
        assert!(cli.options().shadows);
        assert!(!cli.options().soft_shadows);
    }

    #[test]
    fn no_gamma_flag_disables_gamma() {
        let cli = parse(&["--no-gamma", "scene.json"]).unwrap();
        assert!(!cli.options().gamma);
        assert!(cli.options().diffuse);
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
