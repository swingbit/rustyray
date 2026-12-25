# rustrace

A small, incremental ray tracer written in Rust for learning how ray tracing
works. It starts with the bare minimum: load a scene from JSON, shoot one
primary ray per pixel, and write a PPM image.


## Run

```sh
cargo run -- scenes/simple.json output.ppm
```

Then open `output.ppm` in an image viewer (or convert it, e.g.
`convert output.ppm output.png`).

Rendering is parallelized with rayon. Use `RAYON_NUM_THREADS=1` to render on a
single thread.

## Scene format

```json
{
  "camera": {
    "position": [0.0, 0.0, 0.0],
    "look_at": [0.0, 0.0, -1.0],
    "up": [0.0, 1.0, 0.0],
    "fov_degrees": 60.0
  },
  "image": { "width": 400, "height": 300 },
  "background": [0.1, 0.1, 0.15],
  "objects": [
    {
      "type": "sphere",
      "center": [0.0, 0.0, -3.0],
      "radius": 1.0,
      "color": [1.0, 0.2, 0.2]
    }
  ],
  "lights": [
    {
      "position": [5.0, 5.0, 0.0],
      "color": [1.0, 1.0, 1.0],
      "intensity": 1.0
    }
  ]
}
```

Colors in the scene file are interpreted as sRGB and converted to linear before rendering.
The output image is sRGB-encoded. A color may be given as an sRGB triple or as a name such as `"red"`, `"gray"`, `"white"`, `"orange"`, etc.
