//! Command-line entry point for `rustrace`.
//!
//! Usage:
//! - `rustrace [OPTIONS] <scene.yaml> [output.ppm]`
//! - `rustrace --serve [--port PORT] [scene.yaml]`

mod cli;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use clap::Parser;
use rustrace::loader::load_scene;
use rustrace::render::render;

fn main() -> ExitCode {
    let cli = cli::Cli::parse();

    if cli.serve {
        let (scenes_dir, initial_scene) = match &cli.scene_path {
            Some(path) => {
                let contents = match std::fs::read_to_string(path) {
                    Ok(contents) => contents,
                    Err(err) => {
                        eprintln!("Failed to read scene '{}': {err}", path.display());
                        return ExitCode::FAILURE;
                    }
                };
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "scene.yaml".to_string());
                let scenes_dir = path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .map(|parent| parent.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                (
                    scenes_dir,
                    Some(rustrace::web::InitialScene { contents, name }),
                )
            }
            None => (PathBuf::from("scenes"), None),
        };
        return match rustrace::web::serve("127.0.0.1", cli.port, scenes_dir, initial_scene) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Web server failed: {err}");
                ExitCode::FAILURE
            }
        };
    }

    let options = cli.options();
    let scene_path = cli
        .scene_path
        .as_ref()
        .expect("clap requires a scene file unless --serve is used");

    let scene = match load_scene(scene_path) {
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
