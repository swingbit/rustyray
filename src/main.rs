//! Command-line entry point for `rustyray`.
//!
//! Usage:
//! - `rustyray [OPTIONS] <scene.yaml> [output.ppm]`
//! - `rustyray --serve [--port PORT] [scene.yaml]`

mod cli;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use clap::Parser;
use rustyray::loader::load_scene;
use rustyray::render::render;

fn main() -> ExitCode {
    let cli = cli::Cli::parse();
    if cli.serve {
        run_web(&cli)
    } else {
        run_render(&cli)
    }
}

/// Start the web interface and serve until the process is stopped.
fn run_web(cli: &cli::Cli) -> ExitCode {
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
                Some(rustyray::web::InitialScene { contents, name }),
            )
        }
        None => (PathBuf::from("scenes"), None),
    };

    match rustyray::web::serve("127.0.0.1", cli.port, scenes_dir, initial_scene) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Web server failed: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Render a scene file to an image file.
fn run_render(cli: &cli::Cli) -> ExitCode {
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
