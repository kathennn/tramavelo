# Tramavelo v0.2.0

Released 25 December 2026. [GitHub release and videos](https://github.com/kathennn/tramavelo/releases/tag/v0.2.0) · [crates.io](https://crates.io/crates/tramavelo/0.2.0) · [Changelog](CHANGELOG.md) · [v0.1.0 notes](release-v0.1.0.md)

Tramavelo v0.1.0 established the CPU workflow: export a self-contained GLB, render PNG frames and optionally encode them with FFmpeg. In v0.2.0, you get more specific diagnostics before rendering a GLB, select acceleration automatically, resume a verified frame sequence and check the MP4 before publishing it. It remains a CPU rasterizer for a documented subset of glTF, not a replacement for Blender or Cycles.

## What changed since v0.1.0

| Area | v0.1.0 | v0.2.0 |
| --- | --- | --- |
| CPU backends | Scalar by default; explicit AVX2 or AVX-512 on x86 | Scalar still default; `auto` selects a supported AVX or ARM64 NEON path at 25 coverage samples. Reports requested, selected and effective paths. |
| Coverage and shadows | `preview` (4) and `max` (25); global shadow setting | Adds `balanced` (9), `custom` and `--coverage-samples`. Keeps `max` and shadow setting 2 as defaults. Individual area lights can disable shadow casting. |
| Materials | Opaque and alpha-mask support; textured shading | Adds glTF `BLEND` compositing in linear light and reduces redundant texture sampling without changing RGB in the matched tests. |
| GLB diagnostics | `inspect` and `validate` reported basic scene and pose information | Structured inventory and diagnostics with codes, paths and hints, including unsupported or approximated features. |
| PNG sequences | Numbered output and no overwrite by default; no verification of previously rendered frames | `--manifest` records inputs and render settings; `--resume` reuses only matching PNGs and safely regenerates missing ones. |
| Video export | Optional FFmpeg H.264 encoding; missing files checked when an explicit count was supplied | Preflights the full selected range before encoding, rejects invalid PNGs and mismatched dimensions, and checks the staged MP4 with ffprobe. |
| Regression checks | Targeted tests and documented manual image comparisons | Frozen decoded-RGB fixtures and native x86-64/ARM64 CI, including real MP4 export. |

## Upgrade from v0.1.0

```sh
cargo install tramavelo --version 0.2.0 --locked
tramavelo --version
```

- **Keep the defaults for existing looks.** `reference` is still the default backend, `max` still uses 25 coverage samples, and shadows still default to 2. `balanced` and `preview` may change pixels; coverage samples are not Cycles path samples. To try acceleration, use `--quality max --backend auto` and compare decoded RGB against `reference` at the same settings. NEON accelerates opaque and masked visibility only; shading stays scalar on that path. Some x86 scenes also use scalar shading.
- **Check materials and light flags.** `casts_shadow: false` on an area light keeps its direct lighting but removes its own shadow test. The compatibility alias `blender_casts_shadow` is only read if `casts_shadow` is absent. `BLEND` changes how transparent surfaces render; it does not add refraction or partial or colored shadows. Neither change implies matching Blender's shading.
- **Update scripts that read diagnostics.** `inspect` and `validate --format json` now use `compatibility_schema: 1` and include structured diagnostics; inspect that schema before parsing fields. Export embedded images and buffers, and validate the camera, clip and look before rendering the full scene.
- **Start a new directory for a managed sequence.** A v0.1.0 frame directory can still be encoded as an unmanaged sequence, but it has no receipts and cannot be adopted with `--resume`. Keep the manifest, receipts and PNGs together. Resume with the exact executable, input bytes, range and settings; a different build requires a new sequence directory.
- **Install ffprobe for MP4 export.** FFmpeg still needs `libx264`. `--size` checks the input and does not resize it; H.264/YUV420p requires even dimensions. If an unmanaged folder contains old frames, pass `--start` and `--count` explicitly. Without a count, the requested sequence runs through the highest matching frame number and rejects gaps. A failed preflight or verification does not replace an existing MP4.

[Full commands, flags and recovery](usage.md) · [Original v0.1.0 usage guide](https://github.com/kathennn/tramavelo/blob/v0.1.0/docs/usage.md)

## Try the new workflow

Run from a checkout with the example files. Use an empty output directory on local storage that supports hard links. After an interruption, repeat the render command with `--resume` in place of `--manifest`.

```sh
tramavelo validate examples/orbital-relay.glb --camera Camera --clip Motion
tramavelo render examples/orbital-relay.glb --camera Camera --clip Motion \
  --frames '0..=11' --fps 24 --size 640x360 --quality max --backend auto \
  --lighting examples/orbital-relay.lights.json --manifest \
  --output orbital-v020-frames --progress jsonl
tramavelo video orbital-v020-frames --manifest --fps 24 --size 640x360 \
  --codec h264 --output orbital-v020.mp4 --progress jsonl --format json
```

This writes 12 PNGs and a verified half-second MP4. Rendering itself does not require FFmpeg. Keep the PNGs for exact image comparisons; the H.264 file is lossy.

## What the measurements show

- [Motion Stage Textured](benchmarks/v020-motion-stage/VALIDATION.md): a portable v0.2.0 development build took a median **0.876 s per PNG** over three 48-frame batches at 540×960, `max`, shadows 4, with AVX-512 and two workers. Zero decoded RGB differences against the scalar reference on that fixture. This is not a full-HD or production speed guarantee.
- [Native x86-64 and ARM64 SIMD](benchmarks/portable-simd/README.md): on the same ARM64 runner and matched 768×432 Orbital Relay frames, NEON took **321.05 ms vs 349.29 ms** per PNG for scalar (8.1% less time), with byte-identical output. Compare speeds within the same host, not across architectures.
- [Animation to verified MP4](benchmarks/animation-video/README.md): the scripted 48-frame Orbital Relay example at 640×360 and `balanced` took **6.39 s** from generated GLB to verified MP4, including **0.18 s** for encode. It does not include Blender, modeling, editing, audio or delivery.
- [AXIOM #24 production report](production/axiom-24/README.md): **13 min 52.9 s** from request to verified MP4 with a release build from the repository before tagging v0.2.0. The previous Short took **33 min 59.8 s**, but scenes, render profile and work allocation differed. That is a production comparison, not a 0.1.0-to-0.2.0 engine benchmark.

## Videos and license

The [GitHub release](https://github.com/kathennn/tramavelo/releases/tag/v0.2.0) has six MP4 downloads: Orbital Relay, Prism Steps, the Orbital Relay workflow clip, Manus AI's kinetic sculpture, and AXIOM #25 (Cucharilla) and #26 (Perchero). [AXIOM #24 (Tiovivo)](https://youtube.com/shorts/VAW1qweqr4o) is linked only. The crate contains the renderer and its test fixtures, not the MP4s or private production source assets. The [Creator License](../LICENSE) is unchanged.
