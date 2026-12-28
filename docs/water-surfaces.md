# Water surfaces

A close-up of rising water needs three things: a surface that moves, highlights that travel across it, and a fill level that stays inside the vessel. This is a bounded procedural preset for that, not a fluid simulation.

## The primitive

```json
{"id": "water", "primitive": {"shape": "water", "material": "water",
  "fill": 0.55, "rings": 14, "amplitude": 0.012, "period": 1.6, "seed": 1.3,
  "segments": 64, "animation": "Ripple",
  "profile": [[0.34, -0.95], [0.17, -0.72], [0.44, -0.10], [0.47, 0.16], [0.36, 0.84]]}}
```

| Field | Range | Meaning |
| --- | --- | --- |
| `profile` | 2..=64 samples | The vessel profile, the same shape a lathe takes. |
| `fill` | 0..=1 | Where the surface sits in the profile's height range. |
| `rings` | 2..=48 | Concentric bands. Each one is its own node. |
| `segments` | 8..=128 | Facets around each ring. |
| `amplitude` | 0..=0.25 | Vertical travel of a ring. `0` turns the ripple off. |
| `period` | 0.05..=60 | Seconds for one cycle. |
| `phase`, `seed` | any | Offsets so neighbouring rings and separate surfaces do not move in lockstep. |
| `animation` | name | Clip the generated keys join. Defaults to `Ripple`. |

The builder interpolates the vessel radius at `fill`, so the outermost ring stops exactly at the wall: the surface cannot protrude through it, whatever the profile does. Each ring is a shallow cone whose slope alternates outward, and each ring gets translation keys on Y at 16 samples per period. Because the rings tilt and move, the specular response travels across the surface even when the camera is held still.

Everything is a pure function of time, so two renders of the same frame are byte-identical, and a `period` that divides the clip gives a clean loop.

## The example

[`examples/procedural/water-vessel.json`](../examples/procedural/water-vessel.json) is one profile at three fills — low, middle, high — inside glass shells, with a wide camera and a close one.

```bash
tramavelo scene build examples/procedural/water-vessel.json --output /tmp/water.glb
tramavelo render /tmp/water.glb --output water-wide.png --frame 0 --fps 24 --size 640x400 --camera wide
tramavelo render /tmp/water.glb --output water-close.png --frame 6 --fps 24 --size 640x400 --camera close
```

![Water at three fill levels](media/v0.5.0/water/water-wide.png)

![The ripple in close-up](media/v0.5.0/water/water-close.png)

Measured in the sandbox: the build reports 54 nodes, 45 meshes, 9,288 triangles and 482,720 bytes; a 640x400 frame at `--quality max` takes 471.90 ms from the wide camera and 955.70 ms from the close one, where the surface covers much more of the frame.

## What the test checks

`water_surface_fits_the_vessel_and_ripples_deterministically` renders the example and asserts that the waterline row rises from the low fill to the middle one and to the high one, that frame 6 differs from frame 0 with a still camera, that re-rendering frame 0 is byte-identical, and that `amplitude: 0` freezes the surface without changing anything else.

## Limits

- The ripple is vertical motion of concentric rings, not a height field or a wave equation. It reads as water at a distance and in a close-up of a small vessel; it is not a simulation of a real surface.
- Rings are flat bands, so the surface has no foam, spray, refraction or caustics. Reflections come from the ordinary specular path.
- A ring cannot be seen from below once it is inside an opaque vessel wall; the preset is meant for a see-through vessel or an open one.
- The generated keys add one track per ring, which counts against the scene's 32,768 key budget.
