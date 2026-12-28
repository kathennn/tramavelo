# Water surfaces

A close-up of rising water needs three things: a surface that moves, highlights that travel across it, and a fill level that stays inside the vessel. This is a bounded procedural preset for that, not a fluid simulation.

## The primitive

```json
{"id": "water", "primitive": {"shape": "water", "material": "water",
  "fill": 0.55, "rings": 26, "segments": 96, "amplitude": 0.028,
  "radial": 2.0, "angular": 6.0, "period": 1.6, "seed": 1.3,
  "animation": "Ripple",
  "profile": [[0.34, -0.95], [0.17, -0.72], [0.44, -0.10], [0.47, 0.16], [0.36, 0.84]]}}
```

| Field | Range | Meaning |
| --- | --- | --- |
| `profile` | 2..=64 samples | The vessel profile, the same shape a lathe takes. |
| `fill` | 0..=1 | Where the surface sits in the profile's height range. |
| `rings` | 2..=48 | Concentric bands across the surface. |
| `segments` | 8..=128 | Facets around the surface and the volume. |
| `amplitude` | 0..=0.25 | Height of the ripple. `0` turns the effect off. |
| `radial`, `angular` | any | Wave numbers of the long swell, radially and around the axis. |
| `period` | 0.05..=60 | Seconds for one cycle. |
| `seed` | any | Offsets the phase so separate surfaces do not move in lockstep. |
| `animation` | name | Clip the generated keys join. Defaults to `Ripple`. |

The primitive expands into two nodes:

- `…/body` is a lathe of the vessel profile up to the waterline, closed at the bottom. This is the liquid volume, and it is what makes the water read as a filled body rather than a lid.
- `…/surface` is one connected height field over the disc at the waterline.

Both use the vessel radius at `fill`, so the waterline follows the profile. The wall of the volume and the outer edge of the surface are inset by 0.3 % of the radius: sitting exactly on the vessel surface makes the two fight for the same pixels, which shows up as a lattice of bright slivers on the wall.

## Why the surface is one mesh

The surface is a single grid: one vertex on the axis, then `rings` rings of `segments` vertices, two triangles per quad, all wound the same way round. Two things went wrong earlier and are worth not repeating:

- Winding the two halves of a quad in opposite directions leaves half the triangles back-facing, and the surface shades as a checkerboard of facets.
- Duplicating the centre row leaves zero-area triangles on the axis that shade as a dark dot.

Both triangles of every quad therefore turn the same way round, and the axis carries a single vertex.

## The ripple

The height field is a long swell plus a shorter chop:

```
t = r / radius
taper = (1 - t²)²
swell = sin(2π · radial · t + angular · θ)
chop  = sin(2π · (2.7 · radial · t - 0.35) - 1.6 · angular · θ + 1.1)
height = amplitude · taper · (swell + 0.55 · chop) / 1.55
```

The taper takes the ripple to zero at 55 % of the radius, so the outer sheet is flat: the surface meets the vessel instead of poking through it, and the crests stay off the waterline silhouette. That matters at a low camera angle, where the whole disc collapses onto a few pixels and a crest that breaks the edge reads as debris. A single sine reads as a machined groove; the pair reads as a disturbed surface. Normals come from central differences on the same function, so the highlight follows the geometry exactly.

Motion is the surface node's own animation: one full turn per `period` plus a small bob, both keyed at 16 samples per period. The baked pattern is not radially symmetric, so turning it slides the crests around the vessel and the highlights travel with them even when the camera is held still.

Everything is a pure function of time, so two renders of the same frame are byte-identical, and a `period` that divides the clip gives a clean loop.

## The example

[`examples/procedural/water-vessel.json`](../examples/procedural/water-vessel.json) is one profile at three fills — low, middle, high — inside glass shells, with a wide camera and a close one.

```bash
tramavelo scene build examples/procedural/water-vessel.json --output /tmp/water.glb
tramavelo render /tmp/water.glb --output water-wide.png --frame 0 --fps 24 --size 720x460 --camera wide
tramavelo render /tmp/water.glb --output water-close.png --frame 6 --fps 24 --size 720x460 --camera close
```

![Water at three fill levels](media/v0.5.0/water/water-wide.png)

![The ripple in close-up](media/v0.5.0/water/water-close.png)

Measured in the sandbox: the build reports 21 nodes, 9 meshes, 5 lights and 844,836 bytes; a 720x460 frame at `--quality max` takes 1,020.88 ms from the wide camera and 1,757.92 ms from the close one, where the surface and the glass cover most of the frame.

The surface needs light to show: a raking point light low on one side and a second one above and slightly behind the camera give the travelling glints. With a single distant light the surface is a flat tint, because the renderer has no environment map to reflect.

## What the test checks

`water_surface_fits_the_vessel_and_ripples_deterministically` renders the example and asserts that the waterline row rises from the low fill to the middle one and to the high one, that frame 6 differs from frame 0 with a still camera, that re-rendering frame 0 is byte-identical, and that `amplitude: 0` freezes the surface without changing anything else.

## Limits

- The ripple is a height field, not a wave equation. It reads as a disturbed surface in a close-up of a small vessel; it is not a simulation.
- The liquid is opaque. A see-through liquid needs refraction, which this renderer does not do; the glass shell is drawn as stylized glass (see [stylized-glass.md](stylized-glass.md)), not as a refracting medium.
- No foam, spray, bubbles or caustics.
- Each water node adds two tracks (translation and rotation) to the clip, which counts against the scene's 32,768 key budget.
