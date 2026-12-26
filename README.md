# rustrace

A small, incremental ray tracer written in Rust for learning how ray tracing works.
It starts with the bare minimum: load a scene from YAML, shoot one primary ray per pixel, and write a PPM image.


## Run

```sh
cargo run -- scenes/simple.yaml output.ppm
```

Then open `output.ppm` in an image viewer (or convert it, e.g. `convert output.ppm output.png`).

`scenes/simple.yaml` is a minimal example; `scenes/showcase.yaml` demonstrates all supported shapes, materials, and lighting features.

Rendering is parallelized with rayon. Use `RAYON_NUM_THREADS=1` to render on a single thread.

## Web interface

```sh
cargo run --release -- --serve scenes/simple.yaml
```

Then open <http://127.0.0.1:8080>. The page provides a YAML scene editor, render option controls, an image preview, and a PNG download button. Use the scene selector and Load/Save/Save As to load and save YAML files in the server-side scenes folder (the folder containing the initial scene, or `scenes/` when no scene is given). Renders stream pixels to the preview as they are computed, in a shuffled order. Use `--port` to change the port. If no scene file is given, the bundled sample scene is loaded.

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

Colors in the scene file are interpreted as sRGB and converted to linear before rendering.
The output image is sRGB-encoded. A color may be given as an sRGB triple or as a name such as `"red"`, `"gray"`, `"white"`, `"orange"`, etc.

## Shapes

Each object has a `type` and a `material`. Supported shapes:

- `sphere`: `center`, `radius`
- `plane`: `point`, `normal`
- `box`: `center`, `size` (axis-aligned full extents)
- `cylinder`: `center`, `radius`, `height`, optional `axis` (default `[0, 1, 0]`)
- `cone`: `center`, `radius`, `height`, optional `axis` (default `[0, 1, 0]`); the base is at `center - axis * height / 2` and the apex at `center + axis * height / 2`
- `disk`: `center`, `normal`, `radius`

## Depth of field

Set `camera.aperture` to a positive lens radius to enable depth of field. `camera.focus_distance` is the distance from the camera to the focal plane; when omitted or `0`, the camera focuses on `look_at`. Depth of field uses at least 16 samples per pixel; the anti-aliasing sample count can raise this for even smoother blur. It can be toggled with the `Depth of field` render option or `--no-depth-of-field`.
