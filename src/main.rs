//! Command-line entry point for `rustrace`.
//!
//! Usage: `rustrace [OPTIONS] <scene.json> [output.ppm]`

use std::env;
use std::process::ExitCode;

use rustrace::loader::load_scene;
use rustrace::render::{render, RenderOptions};

const USAGE: &str = "\
Usage: rustrace [OPTIONS] <scene.json> [output.ppm]

Options:
  -q, --quality <LEVEL>   Cumulative quality level (default: best)
                            0 = flat surface color only
                            1 = + diffuse shading
                            2 = + shadows
                            3 = + soft shadows
                            4 = + reflections
      --no-diffuse        Disable diffuse shading
      --no-shadow         Disable shadows
      --no-soft-shadow    Disable soft shadows (use hard shadows)
      --no-reflection     Disable reflections
  -h, --help              Show this help

Individual --no-* flags override the quality level.";

struct Cli {
    scene_path: String,
    output_path: String,
    options: RenderOptions,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    let cli = match parse_args(&args) {
        Ok(cli) => cli,
        Err(err) => {
            eprintln!("Error: {err}");
            eprintln!();
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };

    let scene = match load_scene(&cli.scene_path) {
        Ok(scene) => scene,
        Err(err) => {
            eprintln!("Failed to load scene: {err}");
            return ExitCode::FAILURE;
        }
    };

    println!(
        "Loaded scene: {}x{} image, {} object(s), {} light(s)",
        scene.image.width,
        scene.image.height,
        scene.objects.len(),
        scene.lights.len()
    );
    println!("Render options: {}", cli.options);

    let image = render(&scene, &cli.options);

    if let Err(err) = std::fs::write(&cli.output_path, image.to_ppm()) {
        eprintln!("Failed to write '{}': {err}", cli.output_path);
        return ExitCode::FAILURE;
    }

    println!("Wrote {}", cli.output_path);
    ExitCode::SUCCESS
}

fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut quality: Option<u8> = None;
    let mut no_diffuse = false;
    let mut no_shadow = false;
    let mut no_soft_shadow = false;
    let mut no_reflection = false;
    let mut positional: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "-q" | "--quality" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| format!("missing value for '{arg}'"))?;
                quality = Some(parse_quality(value)?);
            }
            "--no-diffuse" => no_diffuse = true,
            "--no-shadow" => no_shadow = true,
            "--no-soft-shadow" => no_soft_shadow = true,
            "--no-reflection" => no_reflection = true,
            _ if arg.starts_with("--quality=") => {
                quality = Some(parse_quality(&arg["--quality=".len()..])?);
            }
            _ if arg.starts_with("-q")
                && arg.len() > 2
                && arg[2..].chars().all(|c| c.is_ascii_digit()) =>
            {
                quality = Some(parse_quality(&arg[2..])?);
            }
            _ if arg.starts_with('-') => {
                return Err(format!("unknown option '{arg}'"));
            }
            _ => positional.push(arg.clone()),
        }
        i += 1;
    }

    if positional.is_empty() {
        return Err("missing scene file".to_string());
    }

    let mut options = match quality {
        Some(level) => RenderOptions::from_quality(level),
        None => RenderOptions::default(),
    };
    if no_diffuse {
        options.diffuse = false;
    }
    if no_shadow {
        options.shadows = false;
    }
    if no_soft_shadow {
        options.soft_shadows = false;
    }
    if no_reflection {
        options.reflections = false;
    }

    Ok(Cli {
        scene_path: positional[0].clone(),
        output_path: positional
            .get(1)
            .cloned()
            .unwrap_or_else(|| "output.ppm".to_string()),
        options,
    })
}

fn parse_quality(value: &str) -> Result<u8, String> {
    value
        .parse::<u8>()
        .map_err(|_| format!("invalid quality level '{value}' (expected a non-negative integer)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn defaults_to_best_quality() {
        let cli = parse_args(&args(&["scene.json"])).unwrap();
        assert_eq!(cli.scene_path, "scene.json");
        assert_eq!(cli.output_path, "output.ppm");
        assert_eq!(cli.options, RenderOptions::default());
    }

    #[test]
    fn quality_level_sets_cumulative_features() {
        let cli = parse_args(&args(&["-q", "0", "scene.json"])).unwrap();
        assert_eq!(cli.options, RenderOptions::from_quality(0));

        let cli = parse_args(&args(&["-q", "2", "scene.json", "out.ppm"])).unwrap();
        assert_eq!(cli.options, RenderOptions::from_quality(2));
        assert_eq!(cli.output_path, "out.ppm");
    }

    #[test]
    fn no_flags_override_quality() {
        let cli = parse_args(&args(&["-q", "2", "--no-shadow", "scene.json"])).unwrap();
        assert!(cli.options.diffuse);
        assert!(!cli.options.shadows);
    }

    #[test]
    fn soft_shadow_flag_overrides_quality() {
        let cli = parse_args(&args(&["-q", "3", "--no-soft-shadow", "scene.json"])).unwrap();
        assert!(cli.options.shadows);
        assert!(!cli.options.soft_shadows);
    }

    #[test]
    fn rejects_unknown_option() {
        assert!(parse_args(&args(&["--bogus", "scene.json"])).is_err());
    }
}
