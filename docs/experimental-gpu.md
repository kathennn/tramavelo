# Experimental Vulkan visibility

This is an opt-in Cargo feature starting in v0.3.0. CPU rendering remains the default and does not require Vulkan. The `gpu` Cargo feature and a working Vulkan driver are needed for `--device gpu`.

Build from source with Rust 1.89 or later:

```sh
cargo build --release --locked --features gpu
```

On a machine with a Vulkan GPU and an installed Vulkan driver, try the included depth and clipping scene. From the repository root:

```sh
target/release/tramavelo render tests/golden/scenes/depth-clipping.glb \
  --device gpu --camera GoldenCamera --rest --frame 0 --size 80x80 \
  --quality max --shadows 0 --exposure 1 --format json --output frame-gpu.png
```

Use `--device cpu` (or omit the flag) for CPU rendering. `--backend auto` and other `--backend` values select CPU paths only. Do not combine `--backend` with `--device gpu`. Both `render` and `bench` accept the device selector. Vulkan mode currently requires one frame in flight (`--jobs 1`, the default). The normal 4, 9 and 25 coverage sample settings work in either mode.

## What runs where

- **Vulkan:** determines the nearest opaque triangle at each coverage sample in eligible tiles. One GPU device is opened per command, then reused across frames. Work and readback are batched to bound memory and the number of triangle checks in a dispatch.
- **CPU:** evaluates animation, clips and bins geometry, reconstructs the visible triangle's interpolants, shades and computes shadows, composites transparency, and encodes PNG. Tiles touched by an alpha-masked triangle use the scalar CPU visibility path so cutout texture sampling and depth order are preserved. Tiles without opaque geometry need no GPU work.

JSON output identifies the adapter and reports the effective `visibility_backend`, `gpu_tiles` and `mask_cpu_tiles` for each rendered frame. `gpu-vulkan+scalar-mask` means the frame used both visibility paths. `scalar-mask` or `scalar` with `gpu_tiles: 0` means no visibility was offloaded. Reused frames are not dispatched again. Use a new output directory when switching devices: managed sequences compare the render settings and selected GPU/driver identity when resuming.

## Tested scope and limits

The shader and readback have been tested on Linux with Mesa lavapipe, a Vulkan **CPU software** adapter, including exact decoded RGB checks against CPU reference renders on synthetic scenes. This does not verify physical GPU drivers, performance, or bit-for-bit parity for arbitrary scenes. Before relying on a new GPU and driver, compare representative frames against the CPU reference. The readback and remaining CPU stages can limit or cancel out any speedup. A dense tile or a scene that exceeds a Vulkan buffer or work limit fails with an error; use the CPU path for that scene. There is no silent software fallback when a qualifying Vulkan GPU is unavailable.

For development only, `--device gpu --gpu-software` explicitly selects a Vulkan CPU adapter. To run the integration check on Linux, install Mesa's Vulkan drivers and point `VK_DRIVER_FILES` at the lavapipe ICD JSON installed by your distribution (the filename varies):

```sh
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json
cargo test --locked --features gpu --test golden vulkan_software_matches_reference -- --ignored --exact
```
