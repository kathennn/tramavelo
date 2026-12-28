# Tramavelo changelog

Changes in development and in the published versions. See [usage and compatibility](usage.md) for current commands.

## v0.5.0 · 28 December 2026

Motion 2D and 3D finishing work. [GitHub source release](https://github.com/kathennn/tramavelo/releases/tag/v0.5.0) · [crates.io 0.5.0](https://crates.io/crates/tramavelo/0.5.0) · [0.5.0 release notes](release-v0.5.0.md)

### Motion 2D

- Text and captions take an outline and a shadow, and captions can scale the active word without reflowing its neighbours. [#83](https://github.com/kathennn/tramavelo/issues/83)
- Overshoot easings (`back`, `elastic`, `bounce`, `cubic_bezier`) and keys that set only the properties they animate. [#84](https://github.com/kathennn/tramavelo/issues/84)
- Trim-path draw-on and animated dash offsets for stroked paths. [#85](https://github.com/kathennn/tramavelo/issues/85)
- Deterministic particles and group instancing with a seed, reported in `--check`. [#86](https://github.com/kathennn/tramavelo/issues/86)
- Path following and a keyframed 2D camera with pivot, parallax and seeded shake. [#87](https://github.com/kathennn/tramavelo/issues/87)
- Counters with locale grouping, prefixes, suffixes and text templates. [#88](https://github.com/kathennn/tramavelo/issues/88)
- A Python authoring builder that emits schema-1 scenes and validates them with `motion --check`. [#89](https://github.com/kathennn/tramavelo/issues/89)
- Ordered per-layer effect stacks: blur, shadow, glow, outline and motion blur, each with a keyframed strength, plus named `effect_presets`. [#90](https://github.com/kathennn/tramavelo/issues/90)
- `render --motion-overlay SCENE.json` composites a motion scene over each glTF frame, and the scene, its fonts and its images join the manifest fingerprint.
- Path morph: a shape can keyframe a whole `ops` list and the renderer interpolates between outlines point by point. [#85](https://github.com/kathennn/tramavelo/issues/85)
- Groups clip to an arbitrary path with an optional feathered edge, so a circular magnifier over a map is a clip instead of a mask image. [#90](https://github.com/kathennn/tramavelo/issues/90)
- SVG artwork imports as native paths: shapes, groups, `transform=`, `viewBox`, gradients-to-solid colours and stroke widths become scene layers that scale crisply under a camera zoom. [#90](https://github.com/kathennn/tramavelo/issues/90)
- Blend modes on layers and groups (`multiply`, `screen`, `overlay`), which is how an impact flash and a vignette are a wash rather than a stack of translucent rectangles. [#90](https://github.com/kathennn/tramavelo/issues/90)
- `motion --check` reports the layer effects it compiled and their cost class (`none`, `light`, `moderate`, `heavy`).
- Three story scenes authored natively as the acceptance test for the motion work: a wave impact, a route across a Pacific-centred map built from public-domain Natural Earth coastlines, and a sunset close with a Poppins caption track. [#82](https://github.com/kathennn/tramavelo/issues/82)

### 3D finishing

- A camera depth buffer (`render --depth-out`) and a `post` command that applies depth of field, bloom, a colour grade and film grain to any rendered PNG.
- Shadow maps at 1024 with a smooth-normal bias, which removes the blotches that curved surfaces carried at 384.
- An opt-in hemispheric ambient look with sky and ground radiance and a roughness-dependent specular response. [#78](https://github.com/kathennn/tramavelo/issues/78)
- A lathe primitive revolves an editable radius/height profile with tessellation, open or capped ends, UVs and per-crease hard edges, and materials can take project-local colour, normal and roughness images that the scene builder embeds in the GLB. [#72](https://github.com/kathennn/tramavelo/issues/72)
- A `water` primitive revolves a ripple over a vessel profile: concentric rings that follow the fill level, animate deterministically, and can be switched off with `amplitude: 0`. [#74](https://github.com/kathennn/tramavelo/issues/74)
- Opaque base colour is filtered in linear light and picks its mip level from the pixel footprint, which cuts the shimmer of a minified texture on a moving camera by about a quarter. Data slots keep their previous sampling. [#77](https://github.com/kathennn/tramavelo/issues/77)
- Blended materials can carry a view-dependent rim opacity, so stylized glass stays clear face-on and thickens at its silhouette. Authored with `opacity`, `rim_opacity`, `rim_falloff` and `double_sided`, or with the `TRAMAVELO_rim_opacity` extension on any GLB. [#73](https://github.com/kathennn/tramavelo/issues/73)

### CLI and validation

- `validate` and `inspect` report normal maps without tangents and `KHR_texture_transform` on normal or occlusion slots. [#75](https://github.com/kathennn/tramavelo/issues/75)
- The FFmpeg MP4 path converts to limited-range BT.709 and tags the stream. [#76](https://github.com/kathennn/tramavelo/issues/76)
- `scene sequence preview` and `render` take `--quality preview|balanced|max` and report the effective options. [#79](https://github.com/kathennn/tramavelo/issues/79)

## v0.4.0 · 26 December 2026

Official stable release of the Tramavelo Rust CLI and engine. [GitHub source release](https://github.com/kathennn/tramavelo/releases/tag/v0.4.0) · [crates.io 0.4.0](https://crates.io/crates/tramavelo/0.4.0) · [0.4.0 release notes](release-v0.4.0.md) · [Cargo installation and availability](release-v0.4.0.md#install-the-cli). Beta 1 below refers only to the desktop app.

### CLI and engine

- Added timeline trims, splits, cuts and simple dissolves, a narrow native MP4 path alongside the default FFmpeg path, project draft review, project templates and a serial render queue. [#37](https://github.com/kathennn/tramavelo/pull/37), [#38](https://github.com/kathennn/tramavelo/pull/38), [#50](https://github.com/kathennn/tramavelo/pull/50), [#51](https://github.com/kathennn/tramavelo/pull/51), [#55](https://github.com/kathennn/tramavelo/pull/55)
- Added local WAV mixing, offline music beds, native captions, Linux offline voice selection, local alignment and directed Spanish narration with sound cues and stem exports. [#39](https://github.com/kathennn/tramavelo/pull/39), [#40](https://github.com/kathennn/tramavelo/pull/40), [#41](https://github.com/kathennn/tramavelo/pull/41), [#42](https://github.com/kathennn/tramavelo/pull/42), [#43](https://github.com/kathennn/tramavelo/pull/43), [#64](https://github.com/kathennn/tramavelo/pull/64)
- Added procedural 3D scenes, reusable GLB assets and gestures, cinematic shot sequences, named motion presets, 2.5D timeline layers and short portrait captions. Added a measured comparison for a matched 3D workload, not a general hardware speed claim. [#49](https://github.com/kathennn/tramavelo/pull/49), [#53](https://github.com/kathennn/tramavelo/pull/53), [#56](https://github.com/kathennn/tramavelo/pull/56), [#57](https://github.com/kathennn/tramavelo/pull/57), [#58](https://github.com/kathennn/tramavelo/pull/58), [#60](https://github.com/kathennn/tramavelo/pull/60), [#62](https://github.com/kathennn/tramavelo/pull/62)
- Kept documentation-only audio audition WAVs in the repository but excluded them from the crates.io source archive. No voice resources or shipped sample projects are removed.

## Tramavelo Desktop v0.4.0 Beta 1

The Beta 1 label applies only to the optional desktop app. [Installers and checksums](https://github.com/kathennn/tramavelo/releases/tag/v0.4.0-beta.1).

- Added the bilingual Qt Quick workbench, with editable local project paths, a 2D/3D sample, silent short previews, time-based cuts and verified MP4 export using a separately installed FFmpeg in the beta. [#66](https://github.com/kathennn/tramavelo/pull/66)
- Added an opt-in local MCP 2025-11-25 stdio bridge, isolated project and output scopes, session review in the desktop app and a generic client example. The beta keeps MCP editing and validation but does not offer MCP rendering/export. [#67](https://github.com/kathennn/tramavelo/pull/67)
- The desktop beta is unsigned and not notarized. Qt 6.12.1 has a known [font-loading issue](https://www.qt.io/blog/security-advisory-cve-2026-124650-qt). This is an automated package qualification, not a physical hardware or machine-support claim.

## [v0.3.0](https://github.com/kathennn/tramavelo/releases/tag/v0.3.0) · 25 December 2026

[Release notes](release-v0.3.0.md) · [crates.io](https://crates.io/crates/tramavelo/0.3.0)

### Added

- Experimental CPU `motion` command for [declarative 2D animation](motion-2d.md), with vector layers, PNG overlays, text, keyframes, timed active-word captions and progress bars. Outputs PNG or ordered RGB24. [#19](https://github.com/kathennn/tramavelo/pull/19)
- Packaged scene guide, two sample scenes and their licensed fonts, plus a three-command quickstart that works with the crates.io install.
- [Vertical motion demo and measurements](benchmarks/motion-2d/README.md). The demo MP4 is in the repository, not in the crate. [#20](https://github.com/kathennn/tramavelo/pull/20)
- Optional `gpu` Cargo feature and `--device cpu|gpu` for `render` and `bench`: [experimental Vulkan visibility](experimental-gpu.md) for supported scenes. CPU remains the default. Shading, shadows, alpha blending and PNG output still use the CPU.

## [v0.2.0](https://github.com/kathennn/tramavelo/releases/tag/v0.2.0) · 25 December 2026

[Release notes and upgrade guide](release-v0.2.0.md) · [crates.io](https://crates.io/crates/tramavelo/0.2.0)

### Added

- Area-light `casts_shadow` and `blender_casts_shadow` alias. A non-shadow-casting light still illuminates the scene. [#10](https://github.com/kathennn/tramavelo/pull/10)
- Exact decoded-RGB goldens for original scenes and CI checks on supported SIMD paths. [#12](https://github.com/kathennn/tramavelo/pull/12)
- Structured GLB diagnostic codes, paths and hints, with inventory and supported-feature reporting in `inspect` and `validate`. [#14](https://github.com/kathennn/tramavelo/pull/14)
- glTF `BLEND`, composited back to front per coverage sample in linear light; transparent surfaces can receive shadows but do not cast partial or colored shadows. [#15](https://github.com/kathennn/tramavelo/pull/15)
- `balanced` (9 coverage samples), `custom` and `--coverage-samples`. [#16](https://github.com/kathennn/tramavelo/pull/16)
- `--backend auto`, portable runtime dispatch, ARM64 NEON opaque/mask visibility, and requested, selected and effective path reporting. [#17](https://github.com/kathennn/tramavelo/pull/17)
- `render --manifest` and `--resume`, with exact build and input fingerprints, per-frame receipts and safe staging. [#18](https://github.com/kathennn/tramavelo/pull/18)

### Changed

- Accelerated textured shading and reused compatible texture-sampling work without RGB changes in the matched regression tests. [#11](https://github.com/kathennn/tramavelo/pull/11), [#13](https://github.com/kathennn/tramavelo/pull/13)
- `video` validates frame presence and dimensions and preflights PNGs or managed receipts before encoding. It checks the staged H.264 output with `ffprobe` and accepts `--size`, `--codec h264` and JSONL progress. Unmanaged input is still supported. [#18](https://github.com/kathennn/tramavelo/pull/18)
- Rust 1.89 is now explicit in the package metadata. The release videos are GitHub assets rather than inclusions in the v0.2.0 crate.
- Defaults are unchanged: scalar `reference`, `max` (25 coverage samples) and shadow setting 2. Existing explicit x86 flags still work on supported CPUs at 25 coverage samples.

## [v0.1.0](https://github.com/kathennn/tramavelo/releases/tag/v0.1.0) · 24 December 2026

[First release notes](release-v0.1.0.md) · [crates.io](https://crates.io/crates/tramavelo/0.1.0)

- First public CPU rasterizer for self-contained GLB exports. Supports perspective cameras, triangle meshes, rigid/TRS animation, skinning, punctual and configured area lights, and opaque and alpha-mask texture materials.
- Included `inspect`, `validate`, `render`, `bench` and optional FFmpeg-based `video` commands. Single PNGs and numbered PNG sequences could be rendered with an explicit camera, clip, frame range or sample timeline, but could not be resumed with verified receipts.
- Included scalar `reference` and opt-in x86 AVX2/AVX-512, with `preview` (4 coverage samples) and `max` (25). ARM64 NEON and automatic backend selection were not available.
- Shipped with the Orbital Relay and Prism Steps synthetic examples, engine-comparison documentation and the original Creator License. The release attached both example videos.
