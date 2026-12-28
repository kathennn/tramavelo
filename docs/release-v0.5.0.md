# Tramavelo 0.5.0

2D motion graphics that stand next to the 3D renderer, and a finishing pass for
everything the 3D side produces. Every feature below ships with an example scene
in `examples/` and a test that keeps it working.

## Motion 2D

A motion scene is one JSON file: layers, keyframes, a camera and a set of
shapes. `tramavelo motion scene.json --output frames/` renders it on the CPU at
the same speed as the 3D side, and `render --motion-overlay scene.json` draws a
motion scene over a 3D render so titles, chips and captions live in the same
pipeline.

- **Effects.** Per-layer and per-group `blur`, `shadow`, `glow`, `outline` and
  `motion_blur`, each with a keyframed strength, plus named `effect_presets` you
  can reuse. `motion --check` reports how many effects a scene compiled and the
  cost class they add.
- **Blend modes.** `multiply`, `screen` and `overlay` on a layer or a group, which
  is how a flash and a vignette are a wash instead of a pile of translucent
  rectangles (`examples/motion/flash-vignette.json`).
- **Clips.** A group clips to a rectangle or to an arbitrary path, with a
  feathered edge. A circular magnifier over a map is a clip, not a mask image
  (`examples/motion/magnifier-clip.json`).
- **SVG artwork.** `{"kind":"svg","file":"character.svg","fit":[x,y,w,h]}` imports
  shapes, groups, `transform=`, `viewBox` and stroke widths as native paths, so
  the artwork stays crisp under a camera zoom (`examples/motion/svg-import.json`).
- **Paths.** Trim-path draw-on, animated dash offsets, and a path morph that
  interpolates a whole outline between keyframes (`examples/motion/path-morph.json`).
- **Text.** Outline and shadow on text and captions, counters with locale
  grouping, and a caption track that highlights the word being spoken without
  reflowing its neighbours.
- **Particles and instancing.** Seeded emitters and group instancing, both
  deterministic, both counted in `--check`.
- **Camera.** A keyframed 2D camera with pivot, parallax, shake, and layers that
  can opt out so a HUD stays put while the world moves.

## 3D finishing

- `render --depth-out` writes a depth buffer, and `post` applies depth of field,
  bloom, a colour grade and film grain to any rendered PNG.
- Shadow maps at 1024 with a smooth-normal bias.
- An opt-in hemispheric ambient look, a lathe primitive, a water primitive,
  view-dependent rim opacity for stylized glass, and linear-light filtering of
  opaque base colour.

## The three story scenes

`#82` asked for three scenes built only from the features above, as the
acceptance test for the motion work. All three are in `examples/motion/`:

| Scene | File | What it uses |
| --- | --- | --- |
| Wave impact | `story-wave-impact.json` | particles, parallax water bands, path foam, chips with shadow, captions |
| Route across the Pacific | `story-map-route.json` | real coastlines, dashed trim path, path-following duck, keyframed camera |
| Sunset close | `story-sunset.json` | gradients, glow, a Poppins caption track with the active word |

The map is drawn from Natural Earth 1:50m land polygons (public domain, no
attribution required), projected around the Pacific and embedded in the scene,
so rendering it needs no data file.

## Fonts and licences

The engine bundles Noto Sans Display Bold and, for the story scenes, Poppins
Bold. Both are licensed under the SIL Open Font License 1.1 and ship with their
licence files (`examples/motion/OFL.txt`, `examples/motion/Poppins-OFL.txt`).

## Install

```sh
cargo install tramavelo --version 0.5.0
```

The desktop app, the AppImage notes and the FFmpeg requirements are unchanged
from 0.4.0; see [release-v0.4.0.md](release-v0.4.0.md).

## Crates

The engine depends on `tramavelo-ease`, so the two publish in order:

```sh
# 1. the easing crate first, because the engine depends on it by version
git clone https://github.com/kathennn/tramavelo-ease
cd tramavelo-ease
cargo package                    # builds the packaged crate before publishing
cargo publish                    # needs a crates.io token

# 2. then the engine
cd ../tramavelo
cargo package
cargo publish
```

Both crates are published: `tramavelo-ease` 0.1.0 and `tramavelo` 0.5.0. The
engine takes the easing crate by version from crates.io, so a clean clone builds
without a sibling checkout; the engine's `cargo package` cannot resolve
`tramavelo-ease 0.1.0` from the registry until step 1 has run, which is exactly
why the order matters.

The engine package carries `src`, `tests`, `examples`, `vendor/pico`, the
licence and the README: 275 files, 10.2 MiB uncompressed and about 4.6 MiB
compressed. `docs/` and the map data stay in the repository, because they would
push the crate past the registry's size limit and the README links to them on
GitHub.
