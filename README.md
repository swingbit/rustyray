# rustyray

<p align="center">
  <img src="rustyray.png" alt="rustyray render" width="800">
</p>

A small ray tracer written in Rust. It renders 3D scenes described in YAML to PPM images, either from the command line or through a local web interface with a live preview.

## Features

- **Shapes**: spheres, planes, axis-aligned boxes, cylinders, cones, and disks.
- **Scene reuse**: named materials and objects, groups, and translate/rotate/scale transforms for instancing.
- **Materials**: diffuse shading, specular highlights, mirror-like reflections, transparent surfaces with refraction, Fresnel reflection, and total internal reflection, plus procedural patterns such as checkers.
- **Lighting**: colored point lights and spherical area lights that cast soft shadows.
- **Camera**: configurable position, look-at target, field of view, and depth of field.
- **Image quality**: stratified anti-aliasing, gamma-correct sRGB output, and a cumulative quality level for quick previews.
- **Performance**: pixels are rendered in parallel with rayon, a bounding volume hierarchy accelerates intersection, and rendering is deterministic.
- **Web interface**: edit scenes in YAML, adjust render options, watch pixels stream into the preview, and download the result as PNG.

## Command line

```sh
cargo run -- scenes/simple.yaml output.ppm
```

Then open `output.ppm` in an image viewer (or convert it, e.g. `convert output.ppm output.png`).

`scenes/simple.yaml` is a minimal example; `scenes/showcase.yaml` demonstrates all supported shapes, materials, and lighting features; `scenes/box_of_spheres.yaml` shows a transparent box of mixed-material spheres on a cone-and-disk pedestal; `scenes/instances.yaml` demonstrates named materials, object definitions, groups, and transforms.

Rendering is parallelized with rayon. Use `RAYON_NUM_THREADS=1` to render on a single thread.

### Render options

By default every rendering feature is enabled. Use `-q`/`--quality` to select a cumulative quality level, or disable individual features with the `--no-*` flags.

| Level | Features enabled |
| --- | --- |
| `0` | Flat object colors only |
| `1` | Diffuse shading |
| `2` | + Shadows |
| `3` | + Soft shadows |
| `4` | + Reflections |
| `5` | + Refraction |
| `6` | + Gamma correction |
| `7` | + Anti-aliasing |
| `8` | + Depth of field (default) |

Additional flags:

- `--aa-samples N` — anti-aliasing samples per pixel (default `4`; `1` disables anti-aliasing)
- `--max-depth N` — maximum recursion depth for reflected and refracted rays (default `5`); raise it for scenes with many nested transparent surfaces
- `--no-diffuse`, `--no-shadow`, `--no-soft-shadow`, `--no-reflection`, `--no-refraction`, `--no-gamma`, `--no-anti-aliasing`, `--no-depth-of-field` — disable individual features, overriding the quality level
- `--no-bvh` — disable the bounding volume hierarchy and fall back to a linear object scan

## Web interface

```sh
cargo run --release -- --serve scenes/simple.yaml
```

Then open <http://127.0.0.1:8080>. The page provides a YAML scene editor powered by Ace (syntax highlighting and rustyray-specific completion for scene keys, object types, material fields, generators, regions, and named colors), render option controls (including AA samples, max depth, and a BVH toggle), an image preview, a Stop button to cancel an in-progress render, and a PNG download button. Use the scene selector and Load/Save/Save As to load and save YAML files in the server-side scenes folder (the folder containing the initial scene, or `scenes/` when no scene is given). Renders stream pixels to the preview as they are computed, in a shuffled order. Use `--port` to change the port. If no scene file is given, the bundled sample scene is loaded.

## Scene format

```yaml
camera:
  position: [0.0, 0.0, 0.0]
  look_at: [0.0, 0.0, -1.0]
  up: [0.0, 1.0, 0.0]
  fov_degrees: 60.0
  aperture: 0.0        # lens radius; 0 is a pinhole camera
  focus_distance: 0.0  # 0 focuses on look_at

image:
  width: 400
  height: 300

background: [0.1, 0.1, 0.15]

objects:
  - type: sphere
    center: [0.0, 0.0, -3.0]
    radius: 1.0
    material:
      color: [1.0, 0.2, 0.2]

lights:
  - position: [5.0, 5.0, 0.0]
    color: white
    intensity: 1.0
```

Colors in the scene file are interpreted as sRGB and converted to linear before rendering. The output image is sRGB-encoded. A color may be given as an sRGB triple or as a name such as `"red"`, `"gray"`, `"white"`, `"orange"`, etc.

## Shapes

Each object has a `type` and a `material`. Supported shapes:

- `sphere`: `center`, `radius`
- `plane`: `point`, `normal`
- `box`: `center`, `size` (axis-aligned full extents)
- `cylinder`: `center`, `radius`, `height`, optional `axis` (default `[0, 1, 0]`)
- `cone`: `center`, `radius`, `height`, optional `axis` (default `[0, 1, 0]`); the base is at `center - axis * height / 2` and the apex at `center + axis * height / 2`
- `disk`: `center`, `normal`, `radius`

## Definitions and transforms

Reusable materials and objects can be defined once under `definitions` and referenced by name. This keeps scenes compact and lets the same object be placed many times with different transforms.

```yaml
definitions:
  materials:
    glass:
      color: [0.85, 0.95, 1.0]
      transparency: 0.9
      refractive_index: 1.5
  objects:
    arm:
      - type: cylinder
        center: [0.0, 0.0, 0.0]
        radius: 0.1
        height: 1.0
        material: glass
      - type: sphere
        center: [0.0, 0.5, 0.0]
        radius: 0.1
        material: glass

objects:
  - type: instance
    definition: arm
    transform:
      translate: [1.0, 0.0, 0.0]
      rotate: [0.0, 45.0, 0.0]
      scale: 1.0
```

- `definitions.materials` — named materials. Any `material:` field (in objects or generators) may be a material name instead of an inline material.
- `definitions.objects` — named objects. A definition is either a single object or a list of objects (a group).
- `instance` — places a named definition. `definition` is the name; `transform` is optional.
- `transform` — wraps a single object with a transform: `transform` and `object`.
- `group` — treats a list of `objects` as one object.

A `transform` has three optional fields:

- `translate` — `[x, y, z]` offset (default `[0, 0, 0]`)
- `rotate` — Euler angles in degrees around X, Y, and Z, applied in that order (default `[0, 0, 0]`)
- `scale` — a single number for uniform scaling or `[x, y, z]` (default `[1, 1, 1]`)

Transforms are applied as scale, then rotate, then translate. Instances are expanded into concrete objects when the scene loads; unknown names and cyclic definitions are reported as errors.

## Generators

A top-level `generators` list describes objects procedurally. Generators are expanded into ordinary objects when the scene is loaded, so they can be mixed freely with explicit `objects`. Expansion is deterministic for a given `seed`.

The supported generator is `sphere_scatter`:

```yaml
generators:
  - type: sphere_scatter
    region:
      type: box
      center: [0.0, 1.5, 0.0]
      size: [1.2, 1.0, 1.2]
    count: 80
    radius: [0.05, 0.18]
    seed: 1
    max_attempts: 500
    materials:
      - color: red
      - color: blue
        specular: [1.0, 1.0, 1.0]
        shininess: 80.0
```

- `region` — where sphere centers are sampled:
  - `box`: `center`, `size`; spheres are placed uniformly inside the box.
  - `disk`: `center`, optional `normal` (default `[0, 1, 0]`), `radius`, optional `inner_radius` (default `0.0`), optional `thickness` (default `0.0`); spheres rest on the side the normal points toward, and `thickness` spreads them further along the normal.
- `count` — number of spheres to place.
- `radius` — `[min, max]` sphere radius.
- `seed` — RNG seed (default `0`).
- `materials` — material palette chosen uniformly for each sphere (default white matte).
- `max_attempts` — placement attempts per sphere before giving up (default `count * 50`).

Generated spheres never overlap each other or spheres already present in `objects`.

## Materials

A material controls how a surface responds to light. All fields are optional:

- `color` — base albedo (default white)
- `specular` — specular highlight color (default black, i.e. no highlight)
- `shininess` — specular exponent (default `1.0`)
- `reflectivity` — fraction of light reflected, `0.0`–`1.0` (default `0.0`)
- `transparency` — fraction of light transmitted, `0.0`–`1.0` (default `0.0`)
- `refractive_index` — index of refraction, e.g. `1.5` for glass or `1.33` for water (default `1.0`)
- `pattern` — optional procedural pattern that overrides `color` across the surface

A `material` field may also be the name of a material defined under `definitions.materials`.

## Patterns

A `pattern` varies the surface color using the hit point's UV coordinates. The supported pattern is `checker`:

```yaml
material:
  pattern:
    type: checker
    color_a: white
    color_b: black
    scale: 1.0
```

- `color_a` — color of the first cell (default white)
- `color_b` — color of the second cell (default black)
- `scale` — size of one checker cell in UV units (default `1.0`)

UV coordinates are in world units for most shapes: planes and disks use a tangent-plane projection, boxes use the two in-face coordinates, and spheres, cylinders, and cones use arc length around the surface. This keeps the checker size consistent across shapes. Pattern colors are interpreted as sRGB and converted to linear like other scene colors.

## Lights

Each light has a `position`, optional `color` (default white), optional `intensity` (default `1.0`), and optional `radius` (default `0.0`). A radius of `0.0` is a point light with hard shadows; a positive radius makes it a spherical area light that produces soft shadows.

## Depth of field

Set `camera.aperture` to a positive lens radius to enable depth of field. `camera.focus_distance` is the distance from the camera to the focal plane; when omitted or `0`, the camera focuses on `look_at`. Depth of field uses at least 16 samples per pixel; the anti-aliasing sample count can raise this for even smoother blur. It can be toggled with the `Depth of field` render option or `--no-depth-of-field`.
