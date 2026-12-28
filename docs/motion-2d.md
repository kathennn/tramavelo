# Motion graphics in Tramavelo (experimental)

`tramavelo motion` renders declarative 2D scenes on the CPU. Layers can be animated, grouped and clipped. The renderer draws paths, flat and gradient fills, strokes, PNG overlays, text, word-by-word highlights and progress bars. It does not need Vulkan or Blender. It is available in the default v0.3.0 crate. For an installed binary without a checkout, start with the [three-command quickstart](https://github.com/kathennn/tramavelo/blob/v0.3.0/README.md#your-first-motion-video-in-three-commands).

## Try it

```sh
cargo build --release --locked
target/release/tramavelo motion examples/motion/signal.json --check
target/release/tramavelo motion examples/motion/signal.json --frame 32 --output signal.png
target/release/tramavelo motion examples/motion/signal.json --output signal-frames --format json
target/release/tramavelo video signal-frames --fps 30 --size 360x640 --count 60 --output signal.mp4
```

The [`signal.json` example](../examples/motion/signal.json) is a complete 2-second scene, including a local font and timed word highlights. The `video` command needs FFmpeg and ffprobe. Motion PNG sequences use `frame-000000.png` numbering, but do not yet support managed manifests or `--resume`. The output directory must be new. If the render fails, a partial frame directory remains for inspection, not for encoding.

[Full vertical demo, source JSON and measured results](benchmarks/motion-2d/README.md).

## Scene format, schema 1

- Root: `schema: 1`, positive `width`, `height`, integer `fps` (1 to 120), total `frames` (1 to 10,000), opaque `background` and ordered `layers`. Optional `fonts` maps aliases to TTF/OTF files next to the scene. All colors are `[red, green, blue, alpha]` byte values. Pixel coordinates start at the top left.
- A **layer** contains a `content` object with a `kind`. Optional `start_ms` (default 0) and `end_ms` are absolute milliseconds; the interval is start-inclusive, end-exclusive. Frame `n` samples at `n * 1000 / fps`, with no rounding to whole milliseconds. Higher layers draw over earlier ones.
- Optional `transform` uses `x`, `y`, `scale_x`, `scale_y`, `rotate_deg` and `opacity`. It scales and rotates around the local origin, then translates. Default is identity. `keys` are strictly ordered `{ "at_ms": ..., "transform": {...}, "ease": "smooth" }` values. Each key defines a complete pose, with omitted fields set to identity defaults. The ease on a key controls the segment arriving at it (`linear`, `hold`, `smooth`, `in`, `out`). Values hold after the last key. For centred zoom or rotation, put the artwork in a `group` with the intended pivot at its local origin.
- `group`: `layers`, optional rectangular `clip: [x, y, width, height]` in local coordinates, and optional `isolated: true` to apply opacity once to the composited group. Non-isolated group opacity multiplies child opacity. Isolated/clipped groups are limited to the first two nesting levels.
- `shape`: `shape.kind` is `rect` (`x`, `y`, `w`, `h`, optional `radius`), `ellipse` (its bounding rectangle), or `path` with `ops`. Path operations are `move`, `line`, `quad`, `cubic` and `close`. Use `p` for coordinate pairs, ordered as control points then endpoint; `close` takes no points. Use at least one of `fill` and `stroke`: solid fill (`color`), linear fill (`from`, `to`, `stops`), radial fill (`center`, `radius`, `stops`), or a stroke (`color`, positive `width`, optional even-length `dash` lengths). Gradient stops are `{ "at": ..., "color": [...] }` in nondecreasing order between 0 and 1.
- `image`: `file` is a PNG path relative to the scene folder. It starts at its native size and uses the layer transform. Files outside the scene directory and unsupported formats are rejected. SVG import is not implemented; use native paths or export a transparent PNG when vector geometry is unavailable.
- `text`: `text` and `style` (`font` alias, integer `size` in pixels, `color`, optional `align: "left"|"center"|"right"`, `max_width`, `line_height`). The transform positions the text baseline. With `max_width`, text can wrap between words, but a single long token is not split. Use an explicit font with the needed glyphs. This version supports ordinary left-to-right text, not shaping for complex scripts, RTL layout, emoji fallback or system-font discovery.
- `captions`: the shared [native caption format](captions.md). Supply inline cues or a local SRT, WebVTT or JSON cue file. Use phrase text or timed/untimed word tokens; the phrase stays visible in gaps, with highlights only for tokens whose complete time interval is active. The default font is bundled, or you can name a local font alias in the style.
- `progress`: `width`, `height`, optional `radius`, `track` and `bar` colors, and `from_ms`/`to_ms`. Progress clamps from 0 to 1. Use one bar for the whole clip or separate bars for individual sections.

`sampled_vectors` is an optional importer format for procedural vector geometry that changes shape on each frame. Point it at relative NDJSON with exactly one JSON array of vector `shape` or `group` layers per frame; these draw under the ordinary layers. This is vector input, not a pre-rendered video or PNG sequence. Prefer ordinary keyframes for new scenes. Sampled tracks can be substantially larger and add per-frame parsing. `--check` checks the whole track, including each record. The renderer also applies limits to canvas size, file bytes, decoded assets, nesting and geometry.

## How a video pipeline can try it without switching production

1. Keep the existing script, narration, word alignment and audio mix. Once the audio cuts are final, export absolute word times in milliseconds, the visual layers and an explicit frame count. Use vectors or regular animation keys for new work; an adapter can convert private procedural vector compositions without asking the original renderer to draw image frames.
2. Stage in a new directory. Run `motion --check --format json`, then render PNGs for review with `--frames` or the whole scene. For the first side-by-side rollout, use the same outline, voice mix, scene boundaries and target resolution/FPS as the existing renderer. Check the first and last frames, cut points, subtitles and actual active-word timing.
3. Encode the staged PNGs with `tramavelo video`, using explicit `--fps`, `--size`, `--count`, and `--audio mix.wav`. The video command stages, checks and publishes the requested file locally. Also check the audio stream and audio/video durations before delivering it. This leaves narration, ASR, mixing and final encoding outside the render engine.
4. For streaming production, use `motion --raw-rgb`. This sends only ordered RGB24 frame bytes to stdout; reports and optional `--progress jsonl` go to stderr. Provide the scene's exact dimensions and FPS to FFmpeg and keep shell `pipefail` enabled. Use a staging name that doesn't overwrite an approved video. Example for a 720×1280, 30 fps scene with a final WAV:

   ```bash
   set -o pipefail
   tramavelo motion scene.json --raw-rgb --threads 2 --format json 2> motion-report.json | \
     ffmpeg -v error -n -f rawvideo -pixel_format rgb24 -video_size 720x1280 -framerate 30 -i - \
       -i mix.wav -map 0:v:0 -map 1:a:0 -c:v libx264 -preset fast -crf 19 \
       -pix_fmt yuv420p -c:a aac -b:a 160k -movflags +faststart staging.mp4
   ```

   Validate with `ffprobe` that the stage has the planned number of video frames, correct FPS and dimensions, and an audio stream matching the intended duration. Do a full decode and inspect playback before promotion. Don't publish partial outputs if either side of the pipe fails. The report's `render_and_output_ms` includes writes and possible encoder backpressure; it is not isolated raster time. Measure the full pipeline separately when comparing renderers.

This is an opt-in render path. It does not change the GLB renderer, production scheduler or publisher. Keep the existing renderer as the fallback until the operator approves test output and measured performance. Compare against the same source and distinguish render time, encoding, audio preparation and authoring.

## Anchor a layer to a glTF node

A layer can be anchored to a named node of the glTF scene it is composited on.
The anchor is a point in that node's local coordinates; every frame the engine
projects it through the render camera and places the layer there, so the layer
follows the node as the scene animates.

```json
{
  "anchor": {"node": "Core", "position": [0.08, 0.05, 0.62]},
  "content": {"kind": "text", "text": "LIVE ANCHOR", "style": {"font": "mono", "size": 12, "color": [180, 255, 237, 255]}}
}
```

- `node` must match exactly one node in the scene; an unknown or ambiguous name
  fails with a clear message.
- `position` is local to that node, so a point on a rotating object stays on the
  same part of it.
- `depth_test` defaults to `true`: pixels of the layer that 3D geometry covers
  are dropped, so an object in front of the anchor hides it. Set it to `false`
  for a marker that must stay visible.
- Anchors work on top-level layers, need a perspective camera, and cannot be
  combined with `sampled_vectors` or layer nesting.
- `render --motion-overlay` asks the renderer for the frame's depth buffer
  automatically when the overlay contains anchors.

Example: [`orbital-anchors.json`](../examples/motion/orbital-anchors.json) puts
a card on the `Core` sphere with depth testing and a marker on the animated
`Signal 1` node without it.

Limits of this first version: the depth test uses opaque and alpha-mask
geometry; `BLEND` materials do not write depth yet, so an anchored layer is not
hidden by them.
