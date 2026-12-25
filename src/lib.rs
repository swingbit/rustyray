//! `rustrace` — a small, incremental ray tracer.
//!
//! The crate is split into a few focused modules so each concept can be
//! learned and extended on its own:
//!
//! - [`math`]   — vectors and rays (the geometry primitives).
//! - [`scene`]  — the in-memory scene description (camera, objects, lights).
//! - [`loader`] — reads a scene from a JSON file.
//! - [`render`] — turns a scene into an image (starts with primary rays only).

pub mod loader;
pub mod math;
pub mod render;
pub mod scene;
