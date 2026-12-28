# Motion 2D: next-version features (working branch)

This page documents the features added after 0.4.0 for the motion engine. Every
item below is covered by `tests/motion_next.rs`, and the reference scene is
[`examples/motion/next-version-demo.json`](../examples/motion/next-version-demo.json).

```sh
tramavelo motion examples/motion/next-version-demo.json --check --format json
tramavelo motion examples/motion/next-version-demo.json --output demo-frames
```

`--check` now reports what the scene uses: `camera`, `counters`,
`outlined_text`, `animated_paths`, and the layer effects with their cost class
(`effects`, `effects_cost`). Every effect runs on its own full-canvas pass, so
the class is `none` for a scene without effects, `light` up to two, `moderate`
up to six and `heavy` above that; the text report adds the same count after the
frame summary only when the scene has effects.

## Easings

The curves live in the separate crate [`tramavelo-ease`](https://github.com/kathennn/tramavelo-ease),
so the engine, the desktop app and any authoring tool share one definition.

| Value | Meaning |
| --- | --- |
| `"linear"`, `"hold"`, `"smooth"`, `"in"`, `"out"` | Unchanged from 0.4.0. |
| `"back"` / `{"back": 2.2}` | Overshoot and settle. The strength is the CSS `back` constant. |
| `"elastic"` / `{"elastic": [1.0, 0.3]}` | Elastic overshoot. |
| `"bounce"` | Three decaying bounces, ending on the target. |
| `{"cubic_bezier": [x1, y1, x2, y2]}` | Any CSS cubic bezier; `x1`/`x2` must be 0..=1. |

## Keys that only animate what they name

A layer with `"keys_inherit": true` fills every omitted field from the previous
pose instead of resetting it to the default:

```json
{"transform": {"scale_x": 2, "scale_y": 2}, "keys_inherit": true,
 "keys": [{"at_ms": 0, "transform": {"x": 0}},
          {"at_ms": 500, "transform": {"x": 20}}]}
```

The scale stays 2. Without `keys_inherit` the 0.4.0 behaviour is unchanged:
omitted fields reset, so old scenes render identically.

## Text and caption outlines, shadows and active-word pop

`text` and `captions` styles accept:

```json
"style": {"font": "display", "size": 66, "color": [255, 255, 255, 255],
          "stroke": {"color": [12, 20, 32, 255], "width": 10},
          "shadow": {"color": [0, 0, 0, 140], "dx": 0, "dy": 6, "blur": 12}}
```

The outline is grown from the glyph mask with a Euclidean distance transform, so
the joins stay round and the outer edge is antialiased. `captions` also accepts
`"active_scale": 1.08` to pop the active word without reflowing its neighbours.

## Counters

```json
{"kind": "counter", "from": 0, "to": 28800, "from_ms": 300, "to_ms": 2600,
 "group": "es", "suffix": " juguetes", "ease": "out",
 "style": {"font": "display", "size": 120, "color": [255, 255, 255, 255]}}
```

`group` is `none`, `es` (`28.800,5`) or `en` (`28,800.5`); `decimals` 0..=6;
`prefix`/`suffix`, or a `template` with `{{value}}`. Layouts for every distinct
value are built once at load time, so a frame only looks the string up.

## Camera, parallax and shake

```json
"camera": {"keys": [{"at_ms": 0, "zoom": 1.0},
                    {"at_ms": 3200, "x": -70, "y": -50, "zoom": 1.22, "ease": "smooth"}],
           "shake": {"seed": 7, "amplitude": 14, "frequency": 7, "decay_ms": 550, "at_ms": 1150, "rotate_deg": 1.2}}
```

The camera zooms and rotates around `pivot` (canvas centre by default). A layer
follows it unless it sets `"camera": false` (captions, HUD) or scales the effect
with `"parallax": 0.35`. Shake is seeded noise with an optional decay, so the
same seed gives the same frames on every render.

## Trimmed paths and animated dashes

`shape.kind: "path"` accepts `trim`, and strokes accept `dash_offset`:

```json
"shape": {"kind": "path", "ops": [...],
          "trim": [{"at_ms": 200, "from": 0.0, "to": 0.002},
                   {"at_ms": 2200, "from": 0.0, "to": 1.0}]},
"stroke": {"color": [246, 202, 91, 255], "width": 16, "dash": [28, 18],
           "dash_offset": [{"at_ms": 200, "value": 0}, {"at_ms": 2200, "value": 140}]}
```

The path is flattened once at load, then trimmed by arc length per frame.

## Path morph

`morph` replaces a fixed `ops` list with keyframed ones. Every key needs the
same operations in the same order; the coordinates interpolate, so a circle can
open into a blob and back:

```json
"shape": {"kind": "path", "morph": [
  {"at_ms": 0, "ops": [{"op": "move", "p": [240, 90]}, {"op": "cubic", "p": [330, 90, 390, 150, 390, 240]}]},
  {"at_ms": 1000, "ops": [{"op": "move", "p": [240, 70]}, {"op": "cubic", "p": [360, 120, 400, 190, 350, 250]}]},
  {"at_ms": 2000, "ops": ["...back to the first shape..."]}
]}
```

Keys need 2 to 8192 operations each and 2 to 512 keys. A key whose operation
kinds differ from the first one is rejected at load rather than drawn wrong.
Morphing and `trim` can be combined: the morphed path is flattened per frame
and then trimmed. See `examples/motion/path-morph.json`, which morphs a circle
into a blob and back over two seconds.

## SVG artwork

Static SVG artwork imports as native paths, so it stays crisp when a camera or
a keyframe scales it up:

```json
{"content": {"kind": "svg", "file": "character.svg", "fit": [40, 40, 400, 400]}}
```

`fit` is `[x, y, width, height]`: the artwork is scaled uniformly into that box
and centred in it, keeping its aspect ratio. Without `fit` it keeps its own
user units at the origin. `viewBox`, `width` and `height` give the artwork its
size.

What the reader understands: `path` (with `M L H V C S Q T A Z`, absolute and
relative; arcs become cubics), `rect` with `rx`/`ry`, `circle`, `ellipse`,
`line`, `polyline`, `polygon`, nested `g` elements, `transform` with
`translate`, `scale`, `rotate`, `matrix`, `skewX`, `skewY`, and `fill`,
`stroke`, `stroke-width`, `opacity`, `fill-opacity`, `stroke-opacity` with
inheritance from the enclosing group (`fill="none"` and `stroke="none"` clear an
inherited paint). Colours: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`,
`rgb(r,g,b[,a])`, and the usual named ones.

What it skips instead of guessing: `text`, `image`, gradients, patterns, masks,
filters and `<use>`. Files are local and must sit inside the scene folder, the
same rule as images. See `examples/motion/character.svg` and
[`examples/motion/svg-import.json`](../examples/motion/svg-import.json).

## Clip to a shape

A group clips its children to a rectangle or to any path, with an optional soft edge:

```json
{"kind": "group",
 "clip": {"shape": {"kind": "ellipse", "x": 60, "y": 60, "w": 170, "h": 170}, "feather": 1.5},
 "layers": [...]}
```

The short form `"clip": [x, y, w, h]` is still a rectangle. The long form takes
`shape` (rect, ellipse, or path with `trim` and `morph`) and `feather`, in pixels
from 0 to 64. The group renders into its own buffer, the mask is filled with the
same transform the layer carries, and for a feather above zero the mask is
blurred once and multiplied into the group's alpha, so the edge fades instead of
stepping. The clip path follows the layer's keys, so a clipped group can move
while it stays cut to its own shape.

Reference: [`examples/motion/magnifier-clip.json`](../examples/motion/magnifier-clip.json),
48 frames, a map with a lens over it: the lens is a group holding a magnified
copy of the map, clipped to an ellipse, with a ring drawn on the same keys.

## Instancing and particle bursts

One authored group, drawn many times, either from an explicit list or from a
seeded scatter:

```json
{"kind": "instance", "of": {"kind": "group", "layers": [...]},
 "scatter": {"seed": 21, "area": [80, 500, 920, 900], "count": 120,
             "scale": [0.5, 1.6], "rotate": [-25, 25], "opacity": [0.5, 1]}}
```

```json
{"kind": "particles", "of": {...}, "seed": 5, "count": 180,
 "lifetime_ms": 1800, "gravity": 900, "drag": 1.2,
 "velocity": [[-620, -780], [620, -180]], "scale": [0.4, 1.4], "spin": [-360, 360]}
```

Both are deterministic: the same seed renders the same frames on any machine.
`--check` reports `instances` and `particles`. The reference scene is
[`examples/motion/particles-demo.json`](../examples/motion/particles-demo.json).

## Measured here

Sandbox: Xeon, 2 vCPU, ~2 GB RAM, no GPU. Not a desktop machine.

| Scene | Work | Time |
| --- | --- | --- |
| `next-version-demo.json` | 1080x1920, 30 fps, 150 frames, 8 layers, camera, counters, outlined captions, trimmed dashed route | 1.61 s total, 10.7 ms/frame with 2 threads (PNG writing included) |
| `signal.json` | 360x640, 60 frames, 9 layers | 126 ms total, 2.1 ms/frame with 2 threads |

## Not in this branch yet

The reusable template gallery that makes a long video fast to assemble, and the
three reference story scenes tracked in #82.
