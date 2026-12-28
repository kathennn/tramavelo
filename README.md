# Tramavelo 0.5.0

[![Tramavelo on Instagram](docs/media/instagram-tramavelo.svg)](https://www.instagram.com/tramavelo/) [![Tramavelo on crates.io](https://img.shields.io/crates/v/tramavelo?logo=rust&label=crates.io&cacheSeconds=300)](https://crates.io/crates/tramavelo) [![Render goldens](https://github.com/kathennn/tramavelo/workflows/Render%20goldens/badge.svg)](https://github.com/kathennn/tramavelo/blob/main/.github/workflows/render-goldens.yml)

**Tramavelo 0.5.0 is the current CLI and Rust engine.** [0.5.0 release notes](docs/release-v0.5.0.md) · [0.5.0 changelog](docs/CHANGELOG.md#v050--28-december-2026) · [0.4.0 release notes](docs/release-v0.4.0.md) · [Cargo installation](#install-the-stable-cli).

**Only the desktop app is in beta.** [Download Tramavelo Desktop Beta 1](#download-desktop-beta-1).

<img src="docs/media/logo.png" alt="Tramavelo logo" width="112">

![Tramavelo. A CPU renderer for glTF scenes, built in Rust.](docs/media/banner.png)

## Watch the Tramavelo trailer

**AI-generated promotional video (Muse Video AI). It was not rendered by Tramavelo.**

https://github.com/user-attachments/assets/61780831-827b-499e-b2b6-543e60efea42

[Download the 33-second trailer (MP4, 13 MB)](docs/media/promo/tramavelo-promo.mp4?raw=true) · [See examples made with Tramavelo](#examples)

Tramavelo renders self-contained glTF binary scenes (`.glb`) into PNG frames on the CPU by default. It is built for machines without a GPU and for scenes modeled and animated in Blender. It also renders declarative 2D motion graphics. It is a rasterizer, not a Blender or Cycles replacement.

## Install the stable CLI

Tramavelo 0.5.0 is the CLI and Rust engine release for CPU rendering of GLB scenes, frame-sequence output, 2D motion graphics with an ordered effect stack, and 3D finishing (depth of field, bloom, grade, grain). The optional desktop app is the only part in Beta 1.

Tramavelo requires Rust 1.89 or newer. Rust 1.89 stabilized the intrinsics used by the AVX-512 backend.

Install 0.5.0 from [crates.io](https://crates.io/crates/tramavelo):

```sh
cargo install tramavelo --version 0.5.0 --locked
tramavelo --help
```

To build 0.5.0 from source, run this from the root of a 0.5.0 checkout:

```sh
cargo install --path . --locked
```

The default install does not require Qt, a GPU, or native MP4 codecs. For MP4 import/export, install FFmpeg with libx264, AAC and ffprobe separately.

## Desktop app (Beta 1)

Tramavelo Desktop uses Qt 6 and the same Rust engine as the CLI. The app opens the bundled 2D/3D timeline, previews frames and short silent clips, and edits clips in English or Spanish.

### Download Desktop Beta 1

| System | Direct download |
| --- | --- |
| Windows x86-64 (`.exe`) | [![Download Windows x86-64 installer](docs/media/desktop/download-beta.svg)](https://github.com/kathennn/tramavelo/releases/download/v0.4.0-beta.1/TramaveloDesktop-0.4.0-beta.1-windows-x86_64.exe) |
| macOS Apple Silicon (M series) (`.dmg`) | [![Download macOS Apple Silicon DMG](docs/media/desktop/download-beta.svg)](https://github.com/kathennn/tramavelo/releases/download/v0.4.0-beta.1/TramaveloDesktop-0.4.0-beta.1-macos-arm64.dmg) |
| macOS Intel (`.dmg`) | [![Download macOS Intel DMG](docs/media/desktop/download-beta.svg)](https://github.com/kathennn/tramavelo/releases/download/v0.4.0-beta.1/TramaveloDesktop-0.4.0-beta.1-macos-x86_64.dmg) |
| Linux x86-64, Debian/Ubuntu (`.deb`) | [![Download Linux x86-64 DEB](docs/media/desktop/download-beta.svg)](https://github.com/kathennn/tramavelo/releases/download/v0.4.0-beta.1/tramavelo-desktop_0.4.0-beta.1_amd64.deb) |
| Linux x86-64, portable (`.AppImage`) | [![Download Linux x86-64 AppImage](docs/media/desktop/download-beta.svg)](https://github.com/kathennn/tramavelo/releases/download/v0.4.0-beta.1/TramaveloDesktop-0.4.0-beta.1-linux-x86_64.AppImage) |

**Before installing:** This desktop beta has no trusted release signature or macOS notarization. Windows or macOS may warn or refuse to open it. Do not bypass system security or managed-device policies. Qt 6.12.1 has a [known font-loading issue](https://www.qt.io/blog/security-advisory-cve-2026-124650-qt) that can close the app. The packages passed automated checks; physical hardware and an AppImage FUSE mount are not qualified. Get SHA-256 checksums, source bundles and full notes from the [official Desktop Beta 1 release](https://github.com/kathennn/tramavelo/releases/tag/v0.4.0-beta.1). A checksum is not a signature.

To use MP4 sources or export MP4, install FFmpeg with libx264, AAC and ffprobe separately. The bundled PNG/WAV project works without FFmpeg. [See the in-app FFmpeg prompt](docs/media/desktop/beta/ffmpeg-install-help.png).

**Running prototype (Linux Wayland, software drawing):** [English home](docs/media/desktop/wayland/home-en.png) · [Spanish home](docs/media/desktop/wayland/home-es.png) · [2D preview](docs/media/desktop/wayland/editor-2d.png) · [3D preview](docs/media/desktop/wayland/editor-3d.png) · [Verified local export](docs/media/desktop/wayland/exported.png) · [Optional chat](docs/media/desktop/wayland/optional-chat.png) · [Timed CPU preview](docs/media/desktop/wayland/timeline-playing.png) · [3D source preview with actual renderer paths](docs/media/desktop/wayland/source-3d-cpu.png) · [Keyboard-ready export path](docs/media/desktop/wayland/export-path-accessible.png).

[Build and package checks](docs/desktop.md) · [Local MCP bridge guide](docs/local-bridge.md).

**Local actions in the native-media development build (Linux Wayland):** [Awaiting permission (English)](docs/media/desktop/wayland/local-bridge-off-en.png) · [Review an edit (Spanish)](docs/media/desktop/wayland/local-bridge-review.png) · [Verified local export (Spanish)](docs/media/desktop/wayland/local-bridge-result.png).

<img width="560" alt="Running Tramavelo Desktop prototype in Spanish showing a 3D portrait preview and clip timeline" src="docs/media/desktop/wayland/editor-3d.png">

**Approved design mockups, not running-app screenshots:** [Home](docs/media/desktop/mockup/01-home.png) · [Editor](docs/media/desktop/mockup/02-editor.png) · [Export](docs/media/desktop/mockup/03-export.png) · [Optional AI](docs/media/desktop/mockup/04-optional-ai.png).

<img width="460" alt="Tramavelo Desktop editor design with a portrait preview, inspector and timeline" src="docs/media/desktop/mockup/02-editor.png">

## Render a scene

```sh
tramavelo inspect examples/orbital-relay.glb --format json
tramavelo validate examples/orbital-relay.glb --camera Camera --clip Motion
tramavelo render examples/orbital-relay.glb --camera Camera --clip Motion \
  --frames '0..=95' --fps 24 --size 768x432 --quality max \
  --lighting examples/orbital-relay.lights.json --manifest --output frames/
tramavelo video frames/ --manifest --fps 24 --size 768x432 --codec h264 \
  --output orbital-relay.mp4
```

`--frame N --output still.png` writes one still. A range is inclusive and names frames `frame-000000.png`, `frame-000001.png`, and so on. The command refuses to replace a file without `--overwrite`. For a managed sequence, start with `--manifest` in an empty directory. After interruption, repeat the same render command with `--resume` instead. It checks the original inputs and reuses only verified frames. See [the animation and MP4 workflow](docs/usage.md#resumable-animation-and-video) for recovery and encoding options.

The default `reference` backend is scalar. Use `--backend auto` for runtime CPU dispatch at 25 coverage samples, or choose `avx2`, `avx512` or `neon` explicitly. x86 paths can accelerate coverage and eligible shading, and ARM64 NEON accelerates coverage while keeping scalar shading. [Read the selected and effective backends](docs/usage.md#backend-selection) in the render output. On a new scene or CPU, test reference and candidate renders before relying on identical output. `--jobs 2` lets two frames overlap within the chosen worker pool; it uses more memory and can improve throughput, not individual frame latency.

From v0.3.0, you can opt into [experimental Vulkan visibility](docs/experimental-gpu.md) with `--features gpu` and `--device gpu`. To install that optional backend, use `cargo install tramavelo --version 0.5.0 --locked --features gpu`. The default installation does not require Vulkan.

## Build a 3D scene without Blender (experimental)

In 0.4.0, `tramavelo scene` builds a self-contained GLB from a versioned JSON description. This original Beacon Keeper example uses built-in primitives, a jointed arm, reusable beacon props and an animated camera. [Generate and render the example](docs/procedural-3d.md) · [Editable scene](examples/procedural/beacon-keeper.json).

| Start (0 s) | Signal (1 s) | Return (2 s) |
| --- | --- | --- |
| [<img src="docs/media/beacon-keeper/frame-000000.png" alt="Beacon Keeper in its resting pose beside two orange beacons" width="232">](docs/media/beacon-keeper/frame-000000.png) | [<img src="docs/media/beacon-keeper/frame-000024.png" alt="Beacon Keeper raises its articulated arm toward the beacon" width="232">](docs/media/beacon-keeper/frame-000024.png) | [<img src="docs/media/beacon-keeper/frame-000048.png" alt="Beacon Keeper lowers its arm as the camera moves closer" width="232">](docs/media/beacon-keeper/frame-000048.png) |

[Reuse cast, props and sets across shots](docs/asset-catalog.md) with a project-local catalog and editable 3D gestures.

[Frame and light a vertical 3D sequence](docs/cinematic-shots.md) with editable camera presets, manual exposure and cuts on exact frames.

## 2D motion graphics

The `motion` command draws flat vector scenes, animated layers, labels and word-by-word captions on the CPU. It outputs PNG frames or a raw RGB stream for FFmpeg. The [scene format and integration guide](docs/motion-2d.md) is also included in the crate at `docs/motion-2d.md`.

### Your first motion video in three commands

After installing Tramavelo, open a fresh directory. The sample files below are pinned to their original public revision. You'll need `curl`, FFmpeg with `libx264`, and `ffprobe`. No checkout, Blender or GPU required.

```sh
curl -fsSL --remote-name-all 'https://raw.githubusercontent.com/kathennn/tramavelo/v0.3.0/examples/motion/{signal.json,NotoSansDisplay-Bold.ttf,OFL.txt}'
tramavelo motion signal.json --output signal-frames
tramavelo video signal-frames --fps 30 --size 360x640 --count 60 --output signal.mp4
```

This produces a silent, two-second `signal.mp4` (60 frames), with timed captions drawn into the picture. The scene and its OFL-licensed font must stay in the same folder.

### What 0.5.0 adds to motion

- **Ordered effects** per layer and group: blur, shadow, glow, outline and motion blur, with keyframed strength and named presets. `motion --check` reports the count and its cost class.
- **Blend modes** (`multiply`, `screen`, `overlay`) so a flash or a vignette is a wash, not a stack of translucent rectangles.
- **Clips** to a rectangle or to any path, with a feathered edge: the circular magnifier in [`examples/motion/magnifier-clip.json`](examples/motion/magnifier-clip.json) is a clip.
- **SVG artwork** imports as native paths, so illustrations stay crisp under a camera zoom ([`examples/motion/svg-import.json`](examples/motion/svg-import.json)).
- **Path morph**, trim-path draw-on, animated dashes, counters, seeded particles and instancing.
- **A 2D camera** with pivot, parallax, seeded shake and layers that opt out of it, so a HUD stays put.

Three scenes built only from those features ship in [`examples/motion/`](examples/motion/): a wave impact, a route across a Pacific-centred map drawn from public-domain Natural Earth coastlines, and a sunset close with a Poppins caption track.

**Why does metal feel colder than wood?** Tramavelo drew all 1,226 frames, from the vector illustrations to the active-word subtitles and progress bars. FFmpeg encoded the result and attached the prepared audio. [Scene, gallery and measured results](docs/benchmarks/motion-2d/README.md).

https://github.com/user-attachments/assets/c2d72d62-d44b-48a7-992a-3d3eb6804c94

## Edit a timeline

[Style short portrait captions](docs/portrait-captions.md) with upper placement, stable word highlights and space reserved for other graphics.

[Add 2.5D layers and timed A/B cards](docs/timeline-layers.md) over 2D and 3D shots, with editable keys and portrait review guides.

Use `tramavelo timeline` to trim, split and join 2D/3D renders, stills and supported MP4 clips in a non-destructive project. Preview a frame, [review a lower-rate draft with portrait safe guides](docs/draft-preview.md), or export a cut with one prepared audio track. [Timeline format and mixed 2D/3D example](docs/timeline.md). FFmpeg and ffprobe remain the default for MP4. The [experimental native media backend](docs/native-media.md) handles a narrower MP4 profile in-process when built from source with `--features native-media`.

[Native captions](docs/captions.md) can draw plain SRT/WebVTT phrases and timed JSON words in 2D scenes or over 3D timeline shots, with a bundled English/Spanish font.

[Align a known narration script](docs/narration-alignment.md) to editable caption cues with verified TTS marks or an optional local English/Spanish model. This path is experimental.

## Start from a template

Use [`tramavelo templates`](docs/templates.md) to list, check, import and create local editable projects. Built-in starters cover vertical explainers, an interactive series and its cover, a procedural 3D showcase, and a title/dissolve timeline. Templates are data only and work without an account or downloads. [See the cover, A/B cards, previous winner and finale](docs/templates.md#interactive-series-example).

[Named motion and transitions](docs/motion-presets.md) add editable layer effects and clip moves without shifting timeline cuts.

[Queue local renders](docs/render-queue.md) to run jobs in order, keep finished outputs and get a job-by-job report.

[Matched 3D benchmark](docs/benchmarks/matched-3d/README.md) measures optional parallel timeline composition without changing any frame.

[Editorial research: three reference formats for Tramavelo (Spanish)](docs/research/portrait-editorial-references.md).

## Mix audio

[Direct Spanish narration and place reusable sound cues](docs/directed-narration.md), with separate editable speech, effects and music stems.

Use [`tramavelo audio mix`](docs/audio-mix.md) to place and trim narration, music and effects, add fades and ducking, and export one measured PCM WAV for the timeline. Mixing does not require FFmpeg. Use [`tramavelo audio music`](docs/music-bed.md) to generate a simple instrumental bed offline from a seed, tempo, length and intensity.

Generate narration with the [offline voice catalog](docs/offline-voices.md) on Linux x86-64 or arm64. The experimental starter voices cover English and Spanish without downloading a model or installing a separate speech tool.

## Examples

### MicroLupa EP-002: El camarón pistola

A 40.3-second portrait explainer **generated with Blender and Tramavelo v0.3.0**. The episode uses MicroLupa Style B: a staged 3D walkthrough. [Format and version details](docs/showcase/microlupa.md).

https://github.com/user-attachments/assets/adad59ed-595c-4d9e-bc86-f2348ce55f52

### Tramavelo feature reel

Originally posted on Instagram (@tramavelo). The feature-demo frames were rendered with Tramavelo; the edit and added text were made separately. The desktop editor shown is a design mockup, not a released app.

https://github.com/user-attachments/assets/de55bce5-0345-44ee-8a03-c9201fcaadb5

[Full video gallery](docs/media/README.md#tramavelo-feature-reel).

### Other examples

**[Orbital Relay](examples/orbital-relay.glb):** nested rotating copper rings around a blue core.

https://github.com/user-attachments/assets/1aade164-43e5-4a7e-910c-55698778ecb3

**[Prism Steps](examples/prism-steps.glb):** staggered iridescent shutters in a dark architectural setting.

https://github.com/user-attachments/assets/7438b6f4-8ee9-405e-af0e-2164f45e527a

Both are purpose-built examples included here. No private benchmark scenes, models, voices or textures are distributed with Tramavelo. [Compatibility and commands](docs/usage.md) · [License](LICENSE).

## Performance

In a private 720×1280 animated benchmark scene with about 570,000 triangles, the frozen scalar reference averaged about 2.19 s per native frame. The 16-lane candidate averaged about 0.61 s in a nine-frame inspection, with zero differences in decoded RGB across 8,294,400 pixels. Two CPU workers on two logical CPUs, 25 coverage samples, the same lights, shadow setting and display transform in both runs. These development timings used a machine-tuned build (`RUSTFLAGS="-C target-cpu=native"`), not a stock portable build. A separate 30-second private throughput gate produced 720 distinct 720×1280 frames at 24 fps. It took **7m 06s of active work** including PNG output, asset loads and H.264 encode, across five batches. It reused a 2-second movement excerpt with 720 distinct native sample times, used two frames in flight, and did not include audio, subtitles, or gaps between batches. A separate clean-install, portable AVX-512 run of all 49 consecutive source frames delivered about 0.74 s per frame by throughput, with zero differences against the frozen scalar reference in 45,158,400 decoded pixels. Exact equality was checked on the full 49-frame source range, not on every one of the 720 interpolated test times. Benchmark results are workload-specific and do not assert Cycles parity or guarantee a render time.

See [reported sandbox timings](docs/sandbox-timings.md) for end-to-end runs and [matched native SIMD timings](docs/benchmarks/portable-simd/README.md) for ARM64 NEON and x86 AVX.

## Measured CPU comparison: Orbital Relay

Same original GLB, camera animation, nine sampled frames, 768×432, two workers on one exposed Intel Xeon core with two logical CPUs. Each result includes rendering and 8-bit RGB PNG output. It excludes initial setup, one warm-up image, and video encoding. Settings are listed because a coverage sample is not a path-tracing sample, and equal sample counts do not imply equal image quality.

| Engine | Configuration | 9 frames | Mean per frame |
| --- | --- | ---: | ---: |
| **Tramavelo 0.1.0** | Portable release, AVX-512, 25 coverage samples, shadow setting 2 | **0.725 s** | **0.081 s** |
| **Mitsuba 3.10.0** | LLVM CPU, 16 path samples, no denoise | **6.368 s** | **0.708 s** |
| **Blender Cycles 4.3.2** | CPU, 16 path samples, Open Image Denoise on CPU | **52.676 s** | **5.853 s** |

Tramavelo and Mitsuba figures are medians of three runs; Cycles is one run. This is a workflow timing on one small scene, **not** a ranking at equal image quality. Cycles and Mitsuba calculate indirect light and reflections differently from Tramavelo. Mitsuba also renders the area emitters as visible meshes. Its screenshot has grain because denoise was off. Import, light-unit conversion, shadow filtering, and AgX implementation also differ. See [method, raw timings and reproduction commands](docs/benchmarks/README.md).

![Orbital Relay frame 48 in Tramavelo, Blender Cycles CPU and Mitsuba CPU, left to right. The images differ in shadows, ground lighting, noise and direct light visibility.](docs/media/orbital-engine-comparison.jpg)

[LuxCoreRender](https://wiki.luxcorerender.org/Render_Configuration) is another offline path tracer with a CPU path mode, not timed here. [Three.js](https://threejs.org/docs/pages/WebGLRenderer.html) is suited to interactive browser 3D through WebGL 2 or [WebGPU with a WebGL 2 fallback](https://threejs.org/docs/pages/WebGPURenderer.html). We did not benchmark its GPU modes or compare browser FPS to offline PNG time.

## Render gallery

Production showcases, synthetic benchmarks and render test scenes. [Video gallery](docs/media/README.md)

### 0.5.0: what changed, in pictures

Every capture below was rendered by this engine from an example in this
repository. [All 41 captures, with the command and the measured cost of each](docs/media/v0.5.0/README.md).

<img src="docs/media/v0.5.0/glass/glass-rim-zoom.png" alt="A stylized glass shell: clear in the middle, thickening at the silhouette" width="240"> <img src="docs/media/v0.5.0/lathe/turned-vessel.png" alt="A turned wood vessel and a marked copy beside it" width="330"> <img src="docs/media/v0.5.0/motion/effects-frame.png" alt="A motion 2D frame with text outline, glow and shadow effects" width="240">

Stylized glass with a view-dependent rim, a lathe profile with embedded wood
textures, and ordered per-layer effects in motion 2D. The pair below shows the
3D finish: the same Orbital Relay frame before and after depth of field.

<img src="docs/media/v0.5.0/post/dof-before.png" alt="Orbital Relay frame before depth of field" width="330"> <img src="docs/media/v0.5.0/post/dof-after.png" alt="The same frame with depth of field" width="330">

<img src="docs/media/v0.5.0/hourglass/sailboat-sloop.png" alt="A sailboat inside a glass hourglass: brass mast, mainsail aft, jib on the forestay" width="240"> <img src="docs/media/v0.5.0/motion/builder-components.png" alt="One builder component placed twice, the second smaller and flipped" width="330">

The 0.5.0 sailboat hourglass, authored in the scene format, and the Python
builder: one component defined once, then placed at full size and again at 0.6
scale and flipped.

### AXIOM #24: El tiovivo que cambiaba de sitio los escaparates

<img src="docs/production/axiom-24/view-01.jpg" alt="Opening shot: a carousel beside a pharmacy" width="220"> <img src="docs/production/axiom-24/view-09.jpg" alt="Door 07 appears between the storefronts" width="220"> <img src="docs/production/axiom-24/view-15.jpg" alt="The carousel as seen through the door's peephole" width="220">

[Production notes and timing breakdown by Instinct](docs/production/axiom-24/README.md) · 13 min 52.9 s from request to verified 30-second MP4. These are production timings, not a controlled engine comparison.

[Watch AXIOM #24 on YouTube](https://youtube.com/shorts/VAW1qweqr4o)

### Kinetic sculpture by Manus AI

https://github.com/user-attachments/assets/510b6564-d656-4e24-9daf-f52480d83c9e

[Reported sandbox timings](docs/sandbox-timings.md#manus-ai-kinetic-sculpture)

Made by Manus AI with Blender and Tramavelo.

<details>
<summary>Show a still from the video</summary>

<img src="docs/media/kinetic-sculpture-manus.jpg" alt="A kinetic sculpture with neon-lit rings and moving arms, rendered with Tramavelo" width="230">

</details>

### Orbital Relay: resumable animation workflow

https://github.com/user-attachments/assets/988cf581-bba0-4693-9daf-e80638c58872

[End-to-end measurements](docs/benchmarks/animation-video/README.md)

### Motion Stage Textured

![A vertical render of the original Motion Stage Textured scene, with lit metallic rings in front of a repeating grid](docs/benchmarks/v020-motion-stage/motion-stage-sample.jpg)

[Benchmark settings, raw timing data and decoded RGB comparison](docs/benchmarks/v020-motion-stage/VALIDATION.md)

### Area lights and materials

![Blender EEVEE and Tramavelo compared with the same warm fill light casting shadows and not casting shadows](docs/benchmarks/area-light-fidelity/shadowless-fill.png)

![Blender Cycles and Tramavelo compared with one change at a time: floor roughness, a normal map, and warmer fill](docs/benchmarks/area-light-fidelity/materials.png)

[Lighting comparison and reproduction steps](docs/benchmarks/area-light-fidelity/README.md). These examples do not claim Cycles parity.

### Visual regression cases

![Scalar reference images for depth, shadows, texture sampling, alpha cutouts and three skinned poses](tests/golden/case-preview.png)

[Fixture manifest, exact RGB checks and how to regenerate reference images](tests/golden/README.md)

### glTF alpha blending

![Original Tramavelo renders showing texture alpha, a moving transparent layer and intersecting transparent surfaces](tests/golden/alpha-blending-preview.png)

[Transparency behavior and limits](docs/usage.md#material-transparency) · [Regression fixtures](tests/golden/README.md)

### Render quality presets

![Matched scalar renders across preview, balanced and max, with zoomed details and median PNG timing](docs/benchmarks/quality-presets/quality-presets.png)

[Preset settings](docs/usage.md#render-quality) · [Timing, peak memory and reproduction](docs/benchmarks/quality-presets/README.md)

## Credits

Copyright (c) 2026 Manuel Echepares Valderrama. The software is free to use under the Tramavelo Creator License, including for commercial work. If you publish a video rendered with Tramavelo, include `Rendered with Tramavelo` in its description or credits. Tramavelo claims no copyright in a video merely because it rendered it. See `LICENSE` for the full terms and applicable exceptions.
