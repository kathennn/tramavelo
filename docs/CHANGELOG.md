# Tramavelo changelog

Changes in development and in the published versions. See [usage and compatibility](usage.md) for current commands.

## Unreleased

- Experimental [timeline editor](timeline.md) for trims, splits, cuts, a simple dissolve, titles and FFmpeg-backed MP4 import/export.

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
