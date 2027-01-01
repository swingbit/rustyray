//! A small local web interface for editing scenes and rendering them.
//!
//! The server exposes a single-page app plus endpoints for scene files and
//! rendering:
//!
//! - `GET /api/scene` returns the initial scene YAML and its suggested file name.
//! - `GET /api/scenes` lists the YAML files in the scenes directory.
//! - `GET /api/scenes/<name>` loads a scene file.
//! - `POST /api/scenes/<name>` saves a scene file.
//! - `POST /api/render` renders a scene and streams pixel updates.
//! - `POST /api/cancel` cancels an in-progress render by its id.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use serde::Deserialize;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::loader::parse_scene;
use crate::options::{Feature, RenderOptions};
use crate::render::{render_with_progress_cancellable, CancelToken};

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLE_CSS: &str = include_str!("../web/style.css");
const ACE_JS: &str = include_str!("../web/ace/ace.js");
const ACE_MODE_YAML: &str = include_str!("../web/ace/mode-yaml.js");
const ACE_EXT_LANGUAGE_TOOLS: &str = include_str!("../web/ace/ext-language_tools.js");
const ACE_EXT_SEARCHBOX: &str = include_str!("../web/ace/ext-searchbox.js");
const ACE_THEME_TOMORROW_NIGHT: &str = include_str!("../web/ace/theme-tomorrow_night.js");
const ACE_WORKER_YAML: &str = include_str!("../web/ace/worker-yaml.js");
const DEFAULT_SCENE: &str = include_str!("../scenes/simple.yaml");

/// Upper bound on anti-aliasing samples accepted from the web interface.
const MAX_AA_SAMPLES: u32 = 64;

/// Upper bound on recursion depth accepted from the web interface.
const MAX_MAX_DEPTH: u32 = 32;

/// The scene shown when the web interface first loads.
pub struct InitialScene {
    /// YAML contents of the scene.
    pub contents: String,
    /// Suggested file name when saving the scene.
    pub name: String,
}

/// Active renders that can be cancelled by id.
#[derive(Default)]
struct RenderRegistry {
    next_id: u64,
    active: HashMap<u64, CancelToken>,
}

impl RenderRegistry {
    /// Register a render token and return its unique id.
    fn register(&mut self, token: CancelToken) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.active.insert(id, token);
        id
    }

    /// Cancel the render with `id`, returning whether it was still active.
    fn cancel(&mut self, id: u64) -> bool {
        match self.active.get(&id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }

    /// Forget a render that has finished.
    fn remove(&mut self, id: u64) {
        self.active.remove(&id);
    }
}

/// Start the web interface and serve requests until the process is stopped.
pub fn serve(
    host: &str,
    port: u16,
    scenes_dir: PathBuf,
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
    let scenes_dir = Arc::new(scenes_dir);
    let renders = Arc::new(Mutex::new(RenderRegistry::default()));

    println!("Web interface available at http://{address}");
    println!("Scenes directory: {}", scenes_dir.display());

    for request in server.incoming_requests() {
        let initial_scene = Arc::clone(&initial_scene);
        let initial_name = Arc::clone(&initial_name);
        let scenes_dir = Arc::clone(&scenes_dir);
        let renders = Arc::clone(&renders);
        thread::spawn(move || {
            handle_request(
                request,
                initial_scene.as_str(),
                initial_name.as_str(),
                scenes_dir.as_path(),
                &renders,
            )
        });
    }

    Ok(())
}

/// Route a single HTTP request to the matching handler.
fn handle_request(
    request: Request,
    initial_scene: &str,
    initial_name: &str,
    scenes_dir: &Path,
    renders: &Arc<Mutex<RenderRegistry>>,
) {
    let method = request.method().clone();
    let path = request.url().split('?').next().unwrap_or("/").to_string();

    if let Some(rest) = path.strip_prefix("/api/scenes/") {
        let name = match percent_decode(rest) {
            Some(name) => name,
            None => {
                respond_text(
                    request,
                    400,
                    "text/plain; charset=utf-8",
                    "invalid scene name",
                );
                return;
            }
        };
        match method {
            Method::Get => handle_load_scene(request, scenes_dir, &name),
            Method::Post => handle_save_scene(request, scenes_dir, &name),
            _ => respond_text(
                request,
                405,
                "text/plain; charset=utf-8",
                "method not allowed",
            ),
        }
        return;
    }

    match (method, path.as_str()) {
        (Method::Get, "/") => respond_text(request, 200, "text/html; charset=utf-8", INDEX_HTML),
        (Method::Get, "/app.js") => {
            respond_text(request, 200, "text/javascript; charset=utf-8", APP_JS)
        }
        (Method::Get, "/style.css") => {
            respond_text(request, 200, "text/css; charset=utf-8", STYLE_CSS)
        }
        (Method::Get, "/ace/ace.js") => {
            respond_text(request, 200, "text/javascript; charset=utf-8", ACE_JS)
        }
        (Method::Get, "/ace/mode-yaml.js") => {
            respond_text(request, 200, "text/javascript; charset=utf-8", ACE_MODE_YAML)
        }
        (Method::Get, "/ace/ext-language_tools.js") => {
            respond_text(
                request,
                200,
                "text/javascript; charset=utf-8",
                ACE_EXT_LANGUAGE_TOOLS,
            )
        }
        (Method::Get, "/ace/ext-searchbox.js") => {
            respond_text(
                request,
                200,
                "text/javascript; charset=utf-8",
                ACE_EXT_SEARCHBOX,
            )
        }
        (Method::Get, "/ace/theme-tomorrow_night.js") => {
            respond_text(
                request,
                200,
                "text/javascript; charset=utf-8",
                ACE_THEME_TOMORROW_NIGHT,
            )
        }
        (Method::Get, "/ace/worker-yaml.js") => {
            respond_text(
                request,
                200,
                "text/javascript; charset=utf-8",
                ACE_WORKER_YAML,
            )
        }
        (Method::Get, "/api/scene") => respond_scene(request, initial_scene, initial_name),
        (Method::Get, "/api/scenes") => {
            let names = list_scenes(scenes_dir);
            respond_text(request, 200, "text/plain; charset=utf-8", &names.join("\n"));
        }
        (Method::Post, "/api/render") => handle_render(request, renders),
        (Method::Post, "/api/cancel") => handle_cancel(request, renders),
        _ => respond_text(request, 404, "text/plain; charset=utf-8", "not found"),
    }
}

/// Respond with the initial scene YAML and its suggested file name.
fn respond_scene(request: Request, scene: &str, name: &str) {
    let response = Response::from_data(scene.as_bytes().to_vec())
        .with_status_code(200)
        .with_header(header("Content-Type", "text/plain; charset=utf-8"))
        .with_header(header("X-Scene-Name", name));
    let _ = request.respond(response);
}

/// Load a scene file from the scenes directory and return its contents.
fn handle_load_scene(request: Request, scenes_dir: &Path, name: &str) {
    if !valid_scene_name(name) {
        respond_text(
            request,
            400,
            "text/plain; charset=utf-8",
            "invalid scene name",
        );
        return;
    }
    match load_scene_file(scenes_dir, name) {
        Ok(contents) => respond_text(request, 200, "text/plain; charset=utf-8", &contents),
        Err(err) => respond_text(request, 404, "text/plain; charset=utf-8", &err),
    }
}

/// Save the request body as a scene file in the scenes directory.
fn handle_save_scene(mut request: Request, scenes_dir: &Path, name: &str) {
    if !valid_scene_name(name) {
        respond_text(
            request,
            400,
            "text/plain; charset=utf-8",
            "invalid scene name",
        );
        return;
    }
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
    match save_scene_file(scenes_dir, name, &body) {
        Ok(()) => respond_text(request, 200, "text/plain; charset=utf-8", name),
        Err(err) => respond_text(request, 500, "text/plain; charset=utf-8", &err),
    }
}

/// List the valid YAML scene files in `scenes_dir`, sorted by name.
fn list_scenes(scenes_dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = match fs::read_dir(scenes_dir) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().map(|kind| kind.is_file()).unwrap_or(false))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| valid_scene_name(name))
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

/// Read a scene file from `scenes_dir`, rejecting unsafe names.
fn load_scene_file(scenes_dir: &Path, name: &str) -> Result<String, String> {
    if !valid_scene_name(name) {
        return Err("invalid scene name".to_string());
    }
    fs::read_to_string(scenes_dir.join(name))
        .map_err(|err| format!("could not read '{name}': {err}"))
}

/// Write a scene file to `scenes_dir`, rejecting unsafe names.
fn save_scene_file(scenes_dir: &Path, name: &str, contents: &str) -> Result<(), String> {
    if !valid_scene_name(name) {
        return Err("invalid scene name".to_string());
    }
    fs::create_dir_all(scenes_dir)
        .map_err(|err| format!("could not create scenes directory: {err}"))?;
    fs::write(scenes_dir.join(name), contents)
        .map_err(|err| format!("could not write '{name}': {err}"))
}

/// Whether `name` is a single YAML file name with no path components.
fn valid_scene_name(name: &str) -> bool {
    if name.is_empty() || name.chars().any(|c| c.is_control()) {
        return false;
    }
    let mut components = Path::new(name).components();
    let is_single_normal = matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none();
    if !is_single_normal {
        return false;
    }
    matches!(
        Path::new(name).extension().and_then(|ext| ext.to_str()),
        Some("yaml" | "yml")
    )
}

/// Decode `%XX` escapes in a URL path segment.
fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let high = (bytes[i + 1] as char).to_digit(16)?;
            let low = (bytes[i + 2] as char).to_digit(16)?;
            out.push((high * 16 + low) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Parse a render request, start rendering in a background thread, and stream
/// the resulting pixels back to the client.
fn handle_render(mut request: Request, renders: &Arc<Mutex<RenderRegistry>>) {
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
    let cancel = CancelToken::new();
    let render_id = {
        let mut registry = renders.lock().unwrap_or_else(|err| err.into_inner());
        registry.register(cancel.clone())
    };
    let cancel_for_callback = cancel.clone();
    let renders_for_thread = Arc::clone(renders);
    // Render in the background so the response can stream pixels as they arrive.
    thread::spawn(move || {
        render_with_progress_cancellable(&scene, &options, &cancel, |index, pixel| {
            // If the client disconnects, the receiver is dropped and sending
            // fails; stop the render instead of computing the whole image.
            if sender.send((index as u32, pixel)).is_err() {
                cancel_for_callback.cancel();
            }
        });
        let mut registry = renders_for_thread
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        registry.remove(render_id);
    });

    let response = Response::new(
        StatusCode(200),
        vec![
            header("Content-Type", "application/octet-stream"),
            header("X-Image-Width", &width.to_string()),
            header("X-Image-Height", &height.to_string()),
            header("X-Render-Id", &render_id.to_string()),
        ],
        PixelStream::new(receiver),
        None,
        None,
    );

    let _ = request.respond(response);
}

/// Cancel an in-progress render identified by the request body.
fn handle_cancel(mut request: Request, renders: &Arc<Mutex<RenderRegistry>>) {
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

    let id: u64 = match body.trim().parse() {
        Ok(id) => id,
        Err(_) => {
            respond_text(
                request,
                400,
                "text/plain; charset=utf-8",
                "invalid render id",
            );
            return;
        }
    };

    let cancelled = {
        let mut registry = renders.lock().unwrap_or_else(|err| err.into_inner());
        registry.cancel(id)
    };
    if cancelled {
        respond_text(request, 200, "text/plain; charset=utf-8", "cancelled");
    } else {
        respond_text(request, 404, "text/plain; charset=utf-8", "render not found");
    }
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
    /// Wrap a pixel receiver in a stream adapter.
    fn new(receiver: Receiver<(u32, [u8; 3])>) -> Self {
        Self {
            receiver,
            buffer: Vec::new(),
            offset: 0,
        }
    }

    /// Fill `buffer` with the next frame, returning `false` when the render ends.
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

/// Respond with a plain-text body and the given status code.
fn respond_text(request: Request, status: u16, content_type: &str, body: &str) {
    let response = Response::from_data(body.as_bytes().to_vec())
        .with_status_code(status)
        .with_header(header("Content-Type", content_type));
    let _ = request.respond(response);
}

/// Build an HTTP header from a name and value.
fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid HTTP header")
}

/// The JSON/YAML body of a `POST /api/render` request.
#[derive(Debug, Deserialize)]
struct RenderRequest {
    /// Scene YAML to render.
    scene: String,
    /// Optional render option overrides.
    #[serde(default)]
    options: RequestOptions,
}

/// Render options supplied by the web interface.
#[derive(Debug, Default, Deserialize)]
struct RequestOptions {
    /// Cumulative quality level, if given.
    quality: Option<u8>,
    /// Anti-aliasing samples per pixel, if given.
    aa_samples: Option<u32>,
    /// Maximum recursion depth for reflected and refracted rays, if given.
    max_depth: Option<u32>,
    /// Individual feature overrides.
    #[serde(default)]
    features: FeatureFlags,
}

/// Per-feature overrides from the web interface.
#[derive(Debug, Default, Deserialize)]
struct FeatureFlags {
    diffuse: Option<bool>,
    shadows: Option<bool>,
    soft_shadows: Option<bool>,
    reflections: Option<bool>,
    refraction: Option<bool>,
    gamma: Option<bool>,
    anti_aliasing: Option<bool>,
    depth_of_field: Option<bool>,
    bvh: Option<bool>,
}

impl RequestOptions {
    /// Resolve the request options into [`RenderOptions`].
    fn into_render_options(self) -> RenderOptions {
        let mut options = match self.quality {
            Some(level) => RenderOptions::from_quality(level),
            None => RenderOptions::default(),
        };
        if let Some(samples) = self.aa_samples {
            options.set_aa_samples(samples.clamp(1, MAX_AA_SAMPLES));
        }
        if let Some(depth) = self.max_depth {
            options.set_max_depth(depth.clamp(1, MAX_MAX_DEPTH));
        }
        let flags = [
            (self.features.diffuse, Feature::Diffuse),
            (self.features.shadows, Feature::Shadows),
            (self.features.soft_shadows, Feature::SoftShadows),
            (self.features.reflections, Feature::Reflections),
            (self.features.refraction, Feature::Refraction),
            (self.features.gamma, Feature::Gamma),
            (self.features.anti_aliasing, Feature::AntiAliasing),
            (self.features.depth_of_field, Feature::DepthOfField),
        ];
        for (enabled, feature) in flags {
            if let Some(enabled) = enabled {
                options.set(feature, enabled);
            }
        }
        if let Some(enabled) = self.features.bvh {
            options.set_bvh(enabled);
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
    fn depth_of_field_feature_can_be_disabled() {
        let body = r#"{ "scene": "", "options": { "features": { "depth_of_field": false } } }"#;
        let request: RenderRequest = serde_yaml_ng::from_str(body).expect("JSON is valid YAML");
        let options = request.options.into_render_options();
        assert!(!options.has(Feature::DepthOfField));
    }

    #[test]
    fn bvh_feature_can_be_disabled() {
        let body = r#"{ "scene": "", "options": { "features": { "bvh": false } } }"#;
        let request: RenderRequest = serde_yaml_ng::from_str(body).expect("JSON is valid YAML");
        let options = request.options.into_render_options();
        assert!(!options.bvh());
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
    fn max_depth_is_parsed_and_clamped() {
        let body = r#"{ "scene": "", "options": { "max_depth": 12 } }"#;
        let request: RenderRequest = serde_yaml_ng::from_str(body).expect("JSON is valid YAML");
        assert_eq!(request.options.into_render_options().max_depth(), 12);

        let body = r#"{ "scene": "", "options": { "max_depth": 1000 } }"#;
        let request: RenderRequest = serde_yaml_ng::from_str(body).expect("JSON is valid YAML");
        assert_eq!(
            request.options.into_render_options().max_depth(),
            MAX_MAX_DEPTH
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

    #[test]
    fn valid_scene_names_are_single_yaml_files() {
        assert!(valid_scene_name("simple.yaml"));
        assert!(valid_scene_name("my scene.yml"));
        assert!(!valid_scene_name(""));
        assert!(!valid_scene_name("notes.txt"));
        assert!(!valid_scene_name("../evil.yaml"));
        assert!(!valid_scene_name("sub/evil.yaml"));
        assert!(!valid_scene_name(".."));
        assert!(!valid_scene_name("bad\nname.yaml"));
    }

    #[test]
    fn percent_decoding_handles_escaped_names() {
        assert_eq!(
            percent_decode("my%20scene.yaml").as_deref(),
            Some("my scene.yaml")
        );
        assert_eq!(
            percent_decode("%2e%2e%2fevil.yaml").as_deref(),
            Some("../evil.yaml")
        );
        assert_eq!(percent_decode("bad%2"), None);
    }

    #[test]
    fn saves_and_loads_scene_files() {
        let dir = std::env::temp_dir().join(format!("rustyray-web-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        save_scene_file(&dir, "new.yaml", "camera: {}\n").unwrap();
        assert_eq!(load_scene_file(&dir, "new.yaml").unwrap(), "camera: {}\n");
        assert!(save_scene_file(&dir, "../evil.yaml", "x").is_err());
        assert!(load_scene_file(&dir, "missing.yaml").is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_only_yaml_scene_files() {
        let dir = std::env::temp_dir().join(format!("rustyray-web-list-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("b.yaml"), "b").unwrap();
        fs::write(dir.join("a.yml"), "a").unwrap();
        fs::write(dir.join("notes.txt"), "n").unwrap();

        assert_eq!(
            list_scenes(&dir),
            vec!["a.yml".to_string(), "b.yaml".to_string()]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_registry_registers_and_cancels() {
        let mut registry = RenderRegistry::default();
        let token = CancelToken::new();
        let id = registry.register(token.clone());
        assert!(!token.is_cancelled());
        assert!(registry.cancel(id));
        assert!(token.is_cancelled());
        assert!(!registry.cancel(id + 1));
    }

    #[test]
    fn render_registry_removes_finished_renders() {
        let mut registry = RenderRegistry::default();
        let token = CancelToken::new();
        let id = registry.register(token.clone());
        registry.remove(id);
        assert!(!registry.cancel(id));
        assert!(!token.is_cancelled());
    }
}
