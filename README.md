# rustrace

A small, incremental ray tracer written in Rust for learning how ray tracing
works. It starts with the bare minimum: load a scene from JSON, shoot one
primary ray per pixel, and write a PPM image.

## Layout

```
rustrace/
├── Cargo.toml
├── scenes/
│   └── simple.json      # example scene description
└── src/
    ├── main.rs          # CLI: load scene -> render -> write PPM
    ├── lib.rs           # module wiring
    ├── math.rs          # Vec3 and Ray
    ├── scene.rs         # Scene, Camera, Object, Sphere, Light (serde)
    ├── loader.rs        # read + parse a scene JSON file
    └── render.rs        # camera rays, ray-sphere intersection, PPM output
```

## Run

```sh
cargo run -- scenes/simple.json output.ppm
```

Then open `output.ppm` in an image viewer (or convert it, e.g.
`convert output.ppm output.png`).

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

## Suggested next steps

1. **Shading** — use the hit point and surface normal to apply diffuse
   lighting from `lights` (Lambert's cosine law).
2. **Shadows** — cast a shadow ray from the hit point toward each light.
3. **More primitives** — add a `Plane` variant to `Object` and an
   intersection routine in `render.rs`.
4. **Materials** — specular highlights, reflection, refraction.
5. **Antialiasing** — average several rays per pixel.
