# Tramavelo usage and compatibility

- Import: one self-contained `.glb` with its binary buffer and PNG/JPEG texture images embedded as buffer views. No sidecar files, external URLs or sparse accessors.
- Scenes: triangles, perspective camera, glTF punctual lights or an optional Tramavelo area-light manifest; TRS animation, rigid props and skinning up to four weight influences. The original Blender file stays in Blender.
- Materials: opaque and alpha-mask, base colors and glTF texture samplers, metallic/roughness, occlusion, emissive, and tangent-space normals. Check the export visually. Rendering does not promise feature-for-feature or color parity with Cycles.
- Out of scope: orthographic rendering, morph targets, Draco/Meshopt, volumes, motion blur, path-traced indirect light and arbitrary Blender shader nodes. Export physically based materials and bake unsupported nodes where appropriate.
- Output: sRGB PNG; optional H.264 MP4 via `tramavelo video` and FFmpeg/libx264 with ffprobe. Optional `--audio` and `--subtitles` are FFmpeg inputs. A timed sequence has no audio unless supplied.
- `--quality` controls coverage sampling. The earlier `preview` and default `max` settings are unchanged; see [Render quality](#render-quality).
- Explicit selections: a camera/clip can be selected by name or numeric index. If there is more than one candidate, select it explicitly. `--rest` disables animation. A JSON `--timeline` can provide an array of animation sample times in seconds. Output stays at the given FPS.
- Diagnostics: `inspect` reports what the loader sees; `validate` checks supported structure and pose samples but cannot promise every animation time or material will look right. `validate --asset-only` does not require a camera. `bench` renders without writing images, reports warmups and work time, and accepts `--format json`. `--progress jsonl` streams per-frame data to stderr during rendering; `--profile` adds internal phase timing.
- Input budgets: GLB at most 256 MiB; up to 8,192 nodes and meshes, 128 clips and embedded images, 2M source vertices, 3M source triangles, 64 MP total embedded images and 8,192 pixels maximum per image edge. The render limits output to 8.3M pixels, at most 10,000 frames per invocation and 4 frames in flight. Large scenes can still consume significant memory, especially with instancing.

## Render quality

| Preset | Coverage per pixel | Default shadow setting | When to use it |
| --- | ---: | ---: | --- |
| `preview` | 4 (2×2) | 2 | Checking camera, framing, timing or major lighting changes. Thin edges can shimmer or look jagged. |
| `balanced` | 9 (3×3) | 2 | Reviewing motion or materials with smoother edges than `preview`, without paying for 25 coverage samples. |
| `max` (default) | 25 (5×5) | 2 | Final raster output or checks that require the existing 25-sample coverage. |
| `custom` | Set with required `--coverage-samples` with `4`, `9` or `25` | 2 | Setting the coverage count explicitly, optionally with a different shadow setting. |

`--coverage-samples` overrides any named preset. `--shadows 0..4` overrides its shadow setting. `0` disables area-light visibility tests; `1` makes one shadow map per shadow-casting area light; settings `2` to `4` increase the map count only for warm, upward-facing area lights (blue channel below 0.18 and positive world-space Z direction). Other casting area lights still use one. A per-light `casts_shadow: false` is respected at every setting.

Coverage finds visible surfaces at subpixel positions. The renderer can shade a pixel interior once when all samples hit the same triangle; coverage samples are not independent path-tracing samples. Changing coverage can change the appearance of edges, thin geometry, alpha details and highlights. Presets do not change output resolution, textures, material models, exposure, FPS or the camera. AVX2, AVX-512 and NEON currently require effective coverage 25; `auto` selects scalar for 4 or 9.

Render and bench print the requested `quality` and effective `coverage_samples` and `shadow_setting` in both text and `--format json`. See [Backend selection](#backend-selection) for requested, selected and effective backends. Use [the matched preset benchmark](benchmarks/quality-presets/README.md) to see examples; these intentional pixel differences are separate from performance changes tested against identical RGB.

## Backend selection

`--backend` selects a CPU path. With the optional `gpu` feature, `--device gpu` selects [experimental Vulkan visibility](experimental-gpu.md) instead; omit `--backend` in that mode.

The default remains scalar `reference`. Choose `--backend auto` for runtime selection. At 25 coverage samples, it chooses AVX-512 when usable, otherwise AVX2, then NEON on capable ARM64, otherwise scalar. AVX-512 requires AVX2, AVX-512F and AVX-512DQ because it shares the AVX2 visibility path. Explicit `avx2`, `avx512` or `neon` requests on incompatible CPUs or coverage grids fail with a diagnostic; only `auto` silently selects a supported backend. NEON accelerates primary opaque/mask visibility, not surface shading. Use a portable build to test this behavior: machine-wide build flags can raise the executable's CPU requirements before dispatch.

Read `backend_requested` for your flag and `backend_selected` for the hardware choice. `visibility_backends` and `shading_backends` list the paths selected across rendered frames for opaque/masked geometry after scene eligibility checks. Each JSON timing row and progress event has `visibility_backend`, `shading_backend` and `transparency_backend`; `--profile` prints the same path names for opaque/mask on stderr. A packet shading path can still mix in scalar work for some samples or materials. Shadows are not included in the visibility field, and transparency is separate (`scalar` if a BLEND pass is configured, absent or `null` otherwise).

## Material transparency

`OPAQUE` and `MASK` write depth as before. `BLEND` uses base-color factor alpha, vertex-color alpha and base-color texture alpha multiplied together. It keeps only fragments in front of the nearest opaque or mask sample, composites them back-to-front at each coverage sample in linear light, then averages samples and applies the display transform. Output is an RGB PNG flattened over the existing background, not a transparent PNG. The per-sample order handles intersecting layers without sorting entire objects. An opaque sample wins depth ties (including a small floating-point tolerance); at identical transparent depth, the later traversed triangle composites on top. Shared triangle edges have a single owner.

Transparent fragments are shaded and sorted on the scalar path even with SIMD enabled for opaque geometry. A tile that exceeds 262,144 nonzero, visible blend fragments fails with a diagnostic rather than dropping layers. `blend_shadow_limit` is a nonblocking warning: blended surfaces can receive shadows but do not cast partial or colored shadows. `BLEND` does not model refraction, glass transmission or volumetric scattering.

## Built-in 3D authoring

Use [`tramavelo scene`](procedural-3d.md) to build primitives, reusable groups and an animated articulated figure into a self-contained GLB without Blender. Then use the same `validate` and `render` commands you would use on an imported GLB.

## Blender export checklist

1. Export as `glTF Binary (.glb)`. Include the scene camera and needed lighting; embed the textures. Use only triangle modes supported by Tramavelo, and apply or bake unsupported modifiers or shader nodes deliberately.
2. Export deforming meshes with joints, weights, normals and tangents. Use the primary UV set for texture maps. Export animation with baked TRS when necessary.
3. Match the desired output aspect to the exported camera and check units. Use `tramavelo inspect` to find the camera, clip and time interval, then render a still before a sequence.
4. Use `--lighting` only for a Tramavelo area-light manifest. The examples show the schema; it is not interchangeable with a generic Blender export. `--reference-settings` and `--lut` are optional and require a matching area-light manifest/settings pair. Without a matching LUT, the built-in display curve is used.

## Resumable animation and video

```sh
tramavelo render examples/orbital-relay.glb --camera Camera --clip Motion \
  --frames '0..=47' --fps 24 --size 640x360 --quality balanced \
  --lighting examples/orbital-relay.lights.json --manifest --output frames/ \
  --progress jsonl --format json
tramavelo video frames/ --manifest --fps 24 --size 640x360 --codec h264 \
  --output orbital-relay.mp4 --progress jsonl --format json
```

1. **Start** with `render --manifest` and a new or empty frame directory. It records the frame indices and sample times, selected camera and clip, effective settings, requested and selected CPU backend, and SHA-256 fingerprints for the exact renderer binary and input file bytes. The receipt for each committed PNG binds its size and fingerprint to the manifest and frame index. Keep `render-manifest.json`, `.tramavelo-frames/` and the PNGs together.
2. **Resume** by replacing `--manifest` with `--resume` and repeating the same render. Use the same executable and input bytes (paths may change), frame range, sample times and settings. Threads and jobs may change. This is useful after Ctrl-C, a killed process or removed PNGs. A compatible receipt by itself allows regeneration; a PNG with no matching receipt, or a changed PNG, is refused without replacing it. Follow the diagnostic and move the unverified PNG separately before trying again. If a receipt itself differs after regeneration, preserve that directory and start a new one. Use one writer per directory and do not change inputs or outputs during a run. Staging prevents partial commits on process interruption; it does not promise recovery after storage or power failure. Once all jobs have stopped, leftover `.render-temp-*` files from a killed process can be removed. Fingerprints catch accidental drift, not intentional edits to both the data and metadata.
3. **Encode** after rendering finishes. If the manifest exists, `video` uses its FPS, dimensions and complete recorded range by default; `--manifest` requires one. An explicit `--start` and `--count` can select a complete subrange. For an unmanaged directory, supply `--start`, `--count`, `--fps` and `--size` for an explicit check; otherwise the defaults are start index 0, the last numbered PNG at or after that index, FPS 24, and the first frame's size. Only consecutive `frame-NNNNNN.png` files of matching even dimensions are accepted for H.264 (`yuv420p`). `--size` checks dimensions; it does not scale. Without a manifest each still PNG is decoded during preflight. FFmpeg must include `libx264`, and ffprobe must be on `PATH`. The output is staged and checked for codec, pixel format, dimensions, FPS, frame count and video duration before it replaces anything. H.264 is lossy; the PNGs are unchanged and remain the exact-quality reference. `--overwrite` is optional for the final MP4, never for a managed render.

With `--progress jsonl`, render writes frame events (`rendered` or `reused`) and video writes `preflight`, `encode` and `verified` events to stderr. `--format json` writes the summary to stdout, including reused and rendered frame counts, or the separate preflight, encode and verification timings. Audio and burned-in subtitles can be supplied as local files with `video --audio` and `--subtitles`; a sequence has no audio unless supplied. [See the measured synthetic workflow](benchmarks/animation-video/README.md).

## Compare exact RGB output

Render the same inputs, times and settings to two directories, first with the `reference` backend and then with the candidate backend. On the same machine, compare decoded RGB bytes for matching filenames; a PNG's metadata or encoder settings may differ without changing its pixels. Keep the reference mode if a new scene fails that test.

No-clobber output uses a same-filesystem hard link for the final commit. If a restricted filesystem does not support hard links, render to local storage; do not use `--overwrite` unless replacing outputs is safe.

## Area-light shadows

Within `formats[].area_lights_and_proxies[]`, set `"casts_shadow": false` to keep an area light's direct contribution but skip that light's visibility test. The field is optional and defaults to `true`. The compatibility alias `blender_casts_shadow` applies only when `casts_shadow` is absent. The selected value must be a JSON boolean. `--shadows 0` still disables all area-light shadow tests, regardless of their flags. The field does not affect glTF punctual lights, which use a different renderer path.

This is a direct-light control, not a bounce light or a Cycles material match. See [the synthetic lighting comparison](benchmarks/area-light-fidelity/README.md) for tested examples, caveats and reproduction steps.

## glTF compatibility report

```sh
tramavelo inspect scene.glb
tramavelo inspect scene.glb --format json
tramavelo validate scene.glb --camera MyCamera --format json
tramavelo validate scene.glb --asset-only --format json
```

`inspect` inventories the exported GLB and checks whether this renderer understands its declared features. `validate` also checks selected camera and lighting inputs and samples animation poses. Use `--asset-only` to skip render-camera checks; this does not turn unsupported mesh or material features into valid inputs. The commands never write frames, load external resources, or claim that a successful check guarantees lighting or animation at every time.

Compatibility JSON has `compatibility_schema: 1`, `ok`, `inventory`, `diagnostics`, `omitted_diagnostics`, and the existing `summary`, `triangles`, `cameras` and `clips` fields. Unavailable post-import data is `null` or an empty list, not a fake count. `inventory` includes count plus indexed entries for scenes, nodes, meshes, materials, textures, images, lights, cameras, animations and skins, with a geometry summary and an extension list. `entries_truncated` means a group exceeded 128 listed entries. The report scans up to 16 MiB of GLB JSON while allowing the existing binary file budget. The diagnostic list is capped at 128 entries; omitted blockers still cause failure.

Each diagnostic has stable `code` and `severity` fields, `path` as a JSON pointer into the raw glTF where available, optional `name`, and a human-readable `message` and `hint`. `blocking` makes a command exit nonzero; `approximated` describes substituted behavior, and `ignored` explains unused optional data or a camera that can be bypassed. Supported declared extensions appear in the inventory without a warning unless their lighting is approximated. Example blockers include sparse accessors, morph targets, required geometry compression, linked image data and orthographic-only camera exports. `--format json` writes the structured report to stdout even when the compatibility check fails; option syntax errors are still reported on stderr before inspection starts.
