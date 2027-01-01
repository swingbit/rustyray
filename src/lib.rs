//! `rustyray` — a small, incremental ray tracer.
//!
//! The crate is split into focused modules so each concept can be learned and
//! extended on its own:
//!
//! - [`math`]      — vectors and rays.
//! - [`color`]     — linear RGB colors and color arithmetic.
//! - [`scene`]     — the in-memory scene description (camera, objects, lights).
//! - [`transform`] — affine transforms for placing and reusing objects.
//! - [`generator`] — procedural object generators expanded at load time.
//! - [`material`]  — surface materials and presets.
//! - [`loader`]    — reads a scene from a YAML file.
//! - [`camera`]    — camera basis and primary-ray generation.
//! - [`intersect`] — ray–object intersection and closest-hit search.
//! - [`bvh`]       — bounding volume hierarchy for accelerating intersection.
//! - [`shading`]   — diffuse, specular, and shadow calculations.
//! - [`options`]   — which rendering features to enable.
//! - [`rng`]       — deterministic sampling.
//! - [`image`]     — image buffer and PPM/PNG encoding.
//! - [`render`]    — turns a scene into an image.
//! - [`web`]       — local web interface for editing and rendering scenes.

#![warn(missing_docs)]
#![forbid(unsafe_code)]

pub mod bvh;
pub mod camera;
pub mod color;
pub mod generator;
pub mod image;
pub mod intersect;
pub mod loader;
pub mod material;
pub mod math;
pub mod options;
pub mod render;
pub mod rng;
pub mod scene;
pub mod shading;
pub mod transform;
pub mod web;

#[cfg(test)]
mod test_util;
