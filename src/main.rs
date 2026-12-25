//! Command-line entry point for `rustrace`.
//!
//! Usage: `rustrace [OPTIONS] <scene.json> [output.ppm]`

mod cli;

use std::env;
use std::process::ExitCode;

use rustrace::loader::load_scene;
use rustrace::render::render;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{}", cli::USAGE);
        return ExitCode::SUCCESS;
    }

    let cli = match cli::parse_args(&args) {
        Ok(cli) => cli,
        Err(err) => {
            eprintln!("Error: {err}");
            eprintln!();
            eprintln!("{}", cli::USAGE);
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
