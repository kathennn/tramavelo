# Tramavelo usage and compatibility

- Import: one self-contained `.glb` with its binary buffer and PNG/JPEG texture images embedded as buffer views. No sidecar files, external URLs or sparse accessors.
- Scenes: triangles, perspective camera, glTF punctual lights or an optional Tramavelo area-light manifest; TRS animation, rigid props and skinning up to four weight influences. The original Blender file stays in Blender.
- Materials: opaque and alpha-mask, base colors and glTF texture samplers, metallic/roughness, occlusion, emissive, and tangent-space normals. Check the export visually. Rendering does not promise feature-for-feature or color parity with Cycles.
- Out of scope: orthographic rendering, morph targets, alpha blend, Draco/Meshopt, volumes, motion blur, path-traced indirect light and arbitrary Blender shader nodes. Export physically based materials and bake unsupported nodes where appropriate.
- Output: sRGB PNG; optional H.264 MP4 via `tramavelo video` and FFmpeg/libx264. Optional `--audio` and `--subtitles` are FFmpeg inputs. A timed sequence has no audio unless supplied.
- `--quality preview` uses 4 coverage samples; `--quality max` uses 25. Interior hits of the same triangle share one shade evaluation at their mean. This is not path-tracing spp. `--shadows` sets the shadow sampling configuration (0 to disable; default 2). The reference and SIMD modes preserve the defined coverage settings.
- Explicit selections: a camera/clip can be selected by name or numeric index. If there is more than one candidate, select it explicitly. `--rest` disables animation. A JSON `--timeline` can provide an array of animation sample times in seconds. Output stays at the given FPS.
- Diagnostics: `inspect` reports what the loader sees; `validate` checks supported structure and pose samples but cannot promise every animation time or material will look right. `validate --asset-only` does not require a camera. `bench` renders without writing images, reports warmups and work time, and accepts `--format json`. `--progress jsonl` streams per-frame data to stderr during rendering; `--profile` adds internal phase timing.
- Input budgets: GLB at most 256 MiB; up to 8,192 nodes and meshes, 128 clips and embedded images, 2M source vertices, 3M source triangles, 64 MP total embedded images and 8,192 pixels maximum per image edge. The render limits output to 8.3M pixels, at most 10,000 frames per invocation and 4 frames in flight. Large scenes can still consume significant memory, especially with instancing.

## Blender export checklist

1. Export as `glTF Binary (.glb)`. Include the scene camera and needed lighting; embed the textures. Use only triangle modes supported by Tramavelo, and apply or bake unsupported modifiers or shader nodes deliberately.
2. Export deforming meshes with joints, weights, normals and tangents. Use the primary UV set for texture maps. Export animation with baked TRS when necessary.
3. Match the desired output aspect to the exported camera and check units. Use `tramavelo inspect` to find the camera, clip and time interval, then render a still before a sequence.
4. Use `--lighting` only for a Tramavelo area-light manifest. The examples show the schema; it is not interchangeable with a generic Blender export. `--reference-settings` and `--lut` are optional and require a matching area-light manifest/settings pair. Without a matching LUT, the built-in display curve is used.

## Compare exact RGB output

Render the same inputs, times and settings to two directories, first with the `reference` backend and then with the candidate backend. On the same machine, compare decoded RGB bytes for matching filenames; a PNG's metadata or encoder settings may differ without changing its pixels. Keep the reference mode if a new scene fails that test.

No-clobber output uses a same-filesystem hard link for the final commit. If a restricted filesystem does not support hard links, render to local storage; do not use `--overwrite` unless replacing outputs is safe.

## Area-light shadows

Within `formats[].area_lights_and_proxies[]`, set `"casts_shadow": false` to keep an area light's direct contribution but skip that light's visibility test. The field is optional and defaults to `true`. The compatibility alias `blender_casts_shadow` applies only when `casts_shadow` is absent. The selected value must be a JSON boolean. `--shadows 0` still disables all area-light shadow tests, regardless of their flags. The field does not affect glTF punctual lights, which use a different renderer path.

This is a direct-light control, not a bounce light or a Cycles material match. See [the synthetic lighting comparison](benchmarks/area-light-fidelity/README.md) for tested examples, caveats and reproduction steps.
