//! A small local web interface for editing scenes and rendering them.
//!
//! The server exposes a single-page app plus two endpoints:
//!
//! - `GET /api/scene` returns the initial scene YAML and its suggested file name.
//! - `POST /api/render` renders a scene and streams pixel updates.

use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;

use serde::Deserialize;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::loader::parse_scene;
use crate::options::{Feature, RenderOptions};
use crate::render::render_with_progress;

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLE_CSS: &str = include_str!("../web/style.css");
const DEFAULT_SCENE: &str = include_str!("../scenes/simple.yaml");

/// Upper bound on anti-aliasing samples accepted from the web interface.
const MAX_AA_SAMPLES: u32 = 64;

/// The scene shown when the web interface first loads.
pub struct InitialScene {
    /// YAML contents of the scene.
    pub contents: String,
    /// Suggested file name when saving the scene.
    pub name: String,
}

/// Start the web interface and serve requests until the process is stopped.
pub fn serve(
    host: &str,
    port: u16,
    initial_scene: Option<InitialScene>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let address = format!("{host}:{port}");
    let server = Server::http(&address)?;
    let initial = initial_scene.unwrap_or_else(|| InitialScene {
        contents: DEFAULT_SCENE.to_string(),
        name: "simple.yaml".to_string(),
    });
    let initial_scene = Arc::new(initial.contents);
    let initial_name = Arc::new(initial.name);

    println!("Web interface available at http://{address}");

    for request in server.incoming_requests() {
        let initial_scene = Arc::clone(&initial_scene);
        let initial_name = Arc::clone(&initial_name);
        thread::spawn(move || {
            handle_request(request, initial_scene.as_str(), initial_name.as_str())
        });
    }

    Ok(())
}

fn handle_request(request: Request, initial_scene: &str, initial_name: &str) {
    let method = request.method().clone();
    let path = request.url().split('?').next().unwrap_or("/").to_string();

    match (method, path.as_str()) {
        (Method::Get, "/") => respond_text(request, 200, "text/html; charset=utf-8", INDEX_HTML),
        (Method::Get, "/app.js") => {
            respond_text(request, 200, "text/javascript; charset=utf-8", APP_JS)
        }
        (Method::Get, "/style.css") => {
            respond_text(request, 200, "text/css; charset=utf-8", STYLE_CSS)
        }
        (Method::Get, "/api/scene") => respond_scene(request, initial_scene, initial_name),
        (Method::Post, "/api/render") => handle_render(request),
        _ => respond_text(request, 404, "text/plain; charset=utf-8", "not found"),
    }
}

fn respond_scene(request: Request, scene: &str, name: &str) {
    let response = Response::from_data(scene.as_bytes().to_vec())
        .with_status_code(200)
        .with_header(header("Content-Type", "text/plain; charset=utf-8"))
        .with_header(header("X-Scene-Name", name));
    let _ = request.respond(response);
}

fn handle_render(mut request: Request) {
    let mut body = String::new();
    if let Err(err) = request.as_reader().read_to_string(&mut body) {
        respond_text(
            request,
            400,
            "text/plain; charset=utf-8",
            &format!("could not read request body: {err}"),
        );
        return;
    }

    let payload: RenderRequest = match serde_yaml_ng::from_str(&body) {
        Ok(payload) => payload,
        Err(err) => {
            respond_text(
                request,
                400,
                "text/plain; charset=utf-8",
                &format!("invalid request: {err}"),
            );
            return;
        }
    };

    let scene = match parse_scene(&payload.scene) {
        Ok(scene) => scene,
        Err(err) => {
            respond_text(request, 400, "text/plain; charset=utf-8", &err.to_string());
            return;
        }
    };

    let options = payload.options.into_render_options();
    let width = scene.image.width;
    let height = scene.image.height;

    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        render_with_progress(&scene, &options, |index, pixel| {
            let _ = sender.send((index as u32, pixel));
        });
    });

    let response = Response::new(
        StatusCode(200),
        vec![
            header("Content-Type", "application/octet-stream"),
            header("X-Image-Width", &width.to_string()),
            header("X-Image-Height", &height.to_string()),
        ],
        PixelStream::new(receiver),
        None,
        None,
    );

    let _ = request.respond(response);
}

/// Maximum number of pixels encoded into a single stream frame.
const PIXELS_PER_FRAME: usize = 1024;

/// A [`Read`] adapter that turns rendered pixels into framed binary updates.
///
/// Each frame is a little-endian `u32` pixel count followed by that many
/// records of `u32` pixel index + `u8` red, green, blue.
struct PixelStream {
    receiver: Receiver<(u32, [u8; 3])>,
    buffer: Vec<u8>,
    offset: usize,
}

impl PixelStream {
    fn new(receiver: Receiver<(u32, [u8; 3])>) -> Self {
        Self {
            receiver,
            buffer: Vec::new(),
            offset: 0,
        }
    }

    fn fill_buffer(&mut self) -> bool {
        self.buffer.clear();
        self.offset = 0;

        let first = match self.receiver.recv() {
            Ok(pixel) => pixel,
            Err(_) => return false,
        };

        let mut pixels = Vec::with_capacity(PIXELS_PER_FRAME);
        pixels.push(first);
        while pixels.len() < PIXELS_PER_FRAME {
            match self.receiver.try_recv() {
                Ok(pixel) => pixels.push(pixel),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }

        self.buffer
            .extend_from_slice(&(pixels.len() as u32).to_le_bytes());
        for (index, [r, g, b]) in pixels {
            self.buffer.extend_from_slice(&index.to_le_bytes());
            self.buffer.push(r);
            self.buffer.push(g);
            self.buffer.push(b);
        }
        true
    }
}

impl Read for PixelStream {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.offset >= self.buffer.len() && !self.fill_buffer() {
            return Ok(0);
        }
        let available = &self.buffer[self.offset..];
        let count = available.len().min(out.len());
        out[..count].copy_from_slice(&available[..count]);
        self.offset += count;
        Ok(count)
    }
}

fn respond_text(request: Request, status: u16, content_type: &str, body: &str) {
    let response = Response::from_data(body.as_bytes().to_vec())
        .with_status_code(status)
        .with_header(header("Content-Type", content_type));
    let _ = request.respond(response);
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid HTTP header")
}

#[derive(Debug, Deserialize)]
struct RenderRequest {
    scene: String,
    #[serde(default)]
    options: RequestOptions,
}

#[derive(Debug, Default, Deserialize)]
struct RequestOptions {
    quality: Option<u8>,
    aa_samples: Option<u32>,
    #[serde(default)]
    features: FeatureFlags,
}

#[derive(Debug, Default, Deserialize)]
struct FeatureFlags {
    diffuse: Option<bool>,
    shadows: Option<bool>,
    soft_shadows: Option<bool>,
    reflections: Option<bool>,
    refraction: Option<bool>,
    gamma: Option<bool>,
    anti_aliasing: Option<bool>,
}

impl RequestOptions {
    fn into_render_options(self) -> RenderOptions {
        let mut options = match self.quality {
            Some(level) => RenderOptions::from_quality(level),
            None => RenderOptions::default(),
        };
        if let Some(samples) = self.aa_samples {
            options.set_aa_samples(samples.clamp(1, MAX_AA_SAMPLES));
        }
        let flags = [
            (self.features.diffuse, Feature::Diffuse),
            (self.features.shadows, Feature::Shadows),
            (self.features.soft_shadows, Feature::SoftShadows),
            (self.features.reflections, Feature::Reflections),
            (self.features.refraction, Feature::Refraction),
            (self.features.gamma, Feature::Gamma),
            (self.features.anti_aliasing, Feature::AntiAliasing),
        ];
        for (enabled, feature) in flags {
            if let Some(enabled) = enabled {
                options.set(feature, enabled);
            }
        }
        options
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json_render_request() {
        let body = r#"{
            "scene": "camera: {}\n",
            "options": {
                "aa_samples": 9,
                "features": { "shadows": false, "reflections": true }
            }
        }"#;
        let request: RenderRequest = serde_yaml_ng::from_str(body).expect("JSON is valid YAML");
        assert_eq!(request.scene, "camera: {}\n");
        let options = request.options.into_render_options();
        assert_eq!(options.aa_samples(), 9);
        assert!(options.has(Feature::AntiAliasing));
        assert!(!options.has(Feature::Shadows));
        assert!(options.has(Feature::Reflections));
        assert!(options.has(Feature::Diffuse));
    }

    #[test]
    fn quality_preset_is_applied_before_feature_overrides() {
        let body =
            r#"{ "scene": "", "options": { "quality": 2, "features": { "soft_shadows": true } } }"#;
        let request: RenderRequest = serde_yaml_ng::from_str(body).expect("JSON is valid YAML");
        let options = request.options.into_render_options();
        assert!(options.has(Feature::Diffuse));
        assert!(options.has(Feature::Shadows));
        assert!(options.has(Feature::SoftShadows));
        assert!(!options.has(Feature::Reflections));
    }

    #[test]
    fn aa_samples_are_clamped() {
        let body = r#"{ "scene": "", "options": { "aa_samples": 1000 } }"#;
        let request: RenderRequest = serde_yaml_ng::from_str(body).expect("JSON is valid YAML");
        assert_eq!(
            request.options.into_render_options().aa_samples(),
            MAX_AA_SAMPLES
        );
    }

    #[test]
    fn pixel_stream_encodes_frames() {
        let (sender, receiver) = mpsc::channel();
        sender.send((0, [1, 2, 3])).unwrap();
        sender.send((5, [4, 5, 6])).unwrap();
        drop(sender);

        let mut stream = PixelStream::new(receiver);
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();

        assert_eq!(bytes.len(), 4 + 2 * 7);
        assert_eq!(&bytes[..4], &2u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &0u32.to_le_bytes());
        assert_eq!(&bytes[8..11], &[1, 2, 3]);
        assert_eq!(&bytes[11..15], &5u32.to_le_bytes());
        assert_eq!(&bytes[15..18], &[4, 5, 6]);
    }

    #[test]
    fn pixel_stream_splits_large_batches_into_frames() {
        let (sender, receiver) = mpsc::channel();
        for index in 0..(PIXELS_PER_FRAME as u32 + 1) {
            sender.send((index, [0, 0, 0])).unwrap();
        }
        drop(sender);

        let mut stream = PixelStream::new(receiver);
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();

        let first_count = u32::from_le_bytes(bytes[..4].try_into().unwrap());
        assert_eq!(first_count as usize, PIXELS_PER_FRAME);
        let first_frame_len = 4 + PIXELS_PER_FRAME * 7;
        let second_count =
            u32::from_le_bytes(bytes[first_frame_len..first_frame_len + 4].try_into().unwrap());
        assert_eq!(second_count, 1);
        assert_eq!(bytes.len(), first_frame_len + 4 + 7);
    }
}
