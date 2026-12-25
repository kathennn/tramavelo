# Motion graphics production-style demo

**Why does metal feel colder than wood?**

https://github.com/user-attachments/assets/c2d72d62-d44b-48a7-992a-3d3eb6804c94

[Reproduce the visuals from JSON](../../../examples/motion/metal-wood.json) · [Format and workflow](../../motion-2d.md) · [Machine-readable results](results.json).

| Two materials | Heat travels through metal | The ice comparison | Recap |
| --- | --- | --- | --- |
| ![A metal spoon and a wooden spoon under the word-by-word caption](materials.jpg) | ![A hand touching a metal spoon; an arrow follows heat into the metal](conduction.jpg) | ![The two ice cubes next to the metal and wood spoons](ice.jpg) | ![The final comparison: same temperature, different heat flow](summary.jpg) |

Tramavelo drew every image in this Spanish clip from vector shapes, gradients, animated groups, fonts and timestamps. The published scene contains no raster images or video layers. The captions, highlighted words, section labels, progress bars and narration disclosure are part of the rendered frames. The narration and music are already in the finished video; generating speech, alignment, writing and mixing audio are outside the renderer. FFmpeg encoded the RGB stream and muxed the soundtrack. The standalone narration recordings and mix are not distributed.

The physics explanation follows the [American Physical Society's teaching guide](https://www.aps.org/learning-resources/getting-warmer-colder): room-temperature metal and wood can feel different because the metal carries heat away from the hand faster. The ice illustration is a qualitative comparison, not a timed experiment or a measurement of the pictured materials.

## Output and measured times

Single runs, portable `--release --locked` build with Rust 1.89.0. The Linux x86-64 sandbox exposed two Intel Xeon logical CPUs. Tramavelo used two render workers; FFmpeg 8.1.3 used libx264 (`fast`, CRF 19), yuv420p and AAC. Both outputs passed full image and audio decode. Source media were ready before the clock started.

| Test | Picture | Duration | Captions | Tramavelo render + RGB writes | Full pipe to MP4 |
| --- | --- | ---: | ---: | ---: | ---: |
| Metal and wood, authored directly in scene JSON | 1,226 frames, 720×1280, 30 fps | 40.867 s | 122 words | 24.27 s | 26.47 s |
| Octopus, private compatibility test converted from procedural Cairo geometry | 1,149 frames, 720×1280, 30 fps | 38.300 s | 100 words | 24.85 s | 27.96 s |

The render column excludes scene load but includes writing to the pipe and any wait for FFmpeg to accept bytes. The full column is elapsed wall time from the prepared scene and audio to an encoded MP4; rendering and encoding overlap. Do not subtract these columns to estimate isolated encoder time. Neither column includes writing, asset creation, conversion from the source project, audio generation/mixing, word alignment, installing dependencies or building. These are not speed comparisons against the old renderer or guarantees for another host.

### Private compatibility check

The octopus fixture used the original eight scene cuts, 100 subtitle words, illustration outlines and synchronized mix. A private adapter exported vector geometry for Tramavelo to draw. No pre-rendered Cairo frames or MP4 pixels were fed back into the renderer. Tramavelo composed the words from the source time cues. The two finished MP4 video streams were compared over all **1,149 decoded frames** using FFmpeg SSIM: mean **0.9904**. The decoded PCM streams matched exactly. The images are not pixel-identical: font rasterization, word-highlight treatment and antialiasing can differ. The source project, recordings, images and octopus MP4 remain private; only aggregate results are published here.

## Reproduce the public visuals

The scene and licensed fonts are in [`examples/motion`](../../../examples/motion). Build the current source and inspect the same frame as the gallery, or render all the silent visuals:

```sh
cargo build --release --locked
target/release/tramavelo motion examples/motion/metal-wood.json --check --format json
target/release/tramavelo motion examples/motion/metal-wood.json --frame 498 --output metal-wood-frame.png
target/release/tramavelo motion examples/motion/metal-wood.json --output metal-wood-frames --threads 2
target/release/tramavelo video metal-wood-frames --fps 30 --size 720x1280 --count 1226 --output metal-wood-silent.mp4
```

Captions are visible even in the silent output, since they are linked to the scene timeline. The published MP4 includes audio and has SHA-256 `78b3349f69fcc4a13bf932760d33973aeeeeee4b2cf50115ccfcd24ee7777f68`. For another video, supply your own timed audio and matching scene, then use the [staged production pipeline](../../motion-2d.md#how-a-video-pipeline-can-try-it-without-switching-production).
