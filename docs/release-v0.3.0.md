# Tramavelo v0.3.0

Tramavelo can now render a 2D motion scene from JSON. `tramavelo motion` ships in the default crates.io install, alongside the existing glTF renderer. No GPU is required for motion.

## Install and try it

```sh
cargo install tramavelo --version 0.3.0 --locked
```

- [Three-command first video](https://github.com/kathennn/tramavelo/blob/v0.3.0/README.md#your-first-motion-video-in-three-commands)
- [Scene format and integration guide](https://github.com/kathennn/tramavelo/blob/v0.3.0/docs/motion-2d.md), included in the crate
- [Vertical demo, gallery and measured results](https://github.com/kathennn/tramavelo/blob/v0.3.0/docs/benchmarks/motion-2d/README.md)
- [Changelog](https://github.com/kathennn/tramavelo/blob/v0.3.0/docs/CHANGELOG.md) · [crates.io](https://crates.io/crates/tramavelo/0.3.0)

## Changes and limits

- **CPU motion graphics:** draw vectors, gradients, text, PNG overlays and progress bars. Animate groups with keyframes and highlight words from supplied timestamps. Render PNGs or stream RGB24 to an encoder. The format is experimental; motion does not generate narration, align speech, mix audio or support managed frame resume. FFmpeg is needed for MP4 output.
- **41-second public demo:** the full video is linked from the gallery. In one two-worker portable CPU run, the prepared scene and audio became a 720×1280, 30 fps MP4 in 26.47 s, including FFmpeg. That excludes asset authoring, narration, alignment and mixing. The downloaded crate includes the scene and fonts, not the MP4 or the private comparison material.
- **Optional Vulkan visibility for glTF:** `cargo install tramavelo --version 0.3.0 --locked --features gpu` makes `--device gpu` available to `render` and `bench` for supported scenes. Vulkan handles opaque visibility; shading, shadows, alpha blending and PNG output remain on the CPU. The default is still CPU. Validation used Mesa's software Vulkan driver; no hardware GPU speedup is claimed. See the [device guide](https://github.com/kathennn/tramavelo/blob/v0.3.0/docs/experimental-gpu.md).

The minimum Rust version is still 1.89. The [Creator License](https://github.com/kathennn/tramavelo/blob/v0.3.0/LICENSE) is unchanged. The sample fonts have their own SIL Open Font License.
