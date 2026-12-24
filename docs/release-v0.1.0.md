# Tramavelo v0.1.0

First release of Tramavelo, a CPU renderer for self-contained glTF binary scenes. Create and animate a scene in Blender, export a `.glb`, and render PNG frames in Rust without a GPU.

## Highlights

- `inspect` and `validate` check scene structure, animation, cameras and supported materials before rendering.
- `render` produces one PNG or a numbered sequence. It supports explicit camera/clip selection and two coverage settings.
- `bench` measures render throughput; `video` optionally encodes a sequence with FFmpeg.
- A scalar reference and opt-in AVX2 and AVX-512 backends let you verify results before switching to accelerated rendering.
- In testing, the installed AVX-512 build matched the frozen scalar reference in every decoded pixel across a 49-frame private source range.
- Two original example scenes are included. The assets used for the private development benchmark are not part of the release.

## Known limitations

This is a specialized rasterizer, not a general Blender or Cycles renderer. Only the documented GLB subset is supported. SIMD availability and performance vary by CPU, material and scene. Validate color and lighting for individual projects.

Tramavelo is free to use, including commercial and monetized videos, under its Creator License. Add `Rendered with Tramavelo` in the description or credits of published videos rendered with it.
