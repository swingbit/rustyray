//! Command-line entry point for `rustrace`.
//!
//! Usage: `rustrace [OPTIONS] <scene.json> [output.ppm]`

mod cli;

use std::process::ExitCode;
use std::time::Instant;

use clap::Parser;
use rustrace::loader::load_scene;
use rustrace::render::render;

fn main() -> ExitCode {
    let cli = cli::Cli::parse();
    let options = cli.options();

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
    println!("Render options: {options}");

    let start = Instant::now();
    let image = render(&scene, &options);
    let elapsed = start.elapsed();
    println!("Rendered in {:.2} ms", elapsed.as_secs_f64() * 1000.0);

    if let Err(err) = std::fs::write(&cli.output_path, image.to_ppm()) {
        eprintln!("Failed to write '{}': {err}", cli.output_path.display());
        return ExitCode::FAILURE;
    }

    println!("Wrote {}", cli.output_path.display());
    ExitCode::SUCCESS
}
