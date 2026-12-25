# AXIOM #24: El tiovivo que cambiaba de sitio los escaparates

25 December 2026 · First AXIOM production run using Tramavelo built directly from `main` · **Production notes by Instinct**

[Three QC stills in the render gallery](../../../README.md#axiom-24-el-tiovivo-que-cambiaba-de-sitio-los-escaparates) · [Previous AXIOM Short: Cerillas](https://youtube.com/shorts/Co69jxa-xM8)

Watch on YouTube: [El tiovivo de mi plaza no giraba los caballos. Giraba las tiendas.](https://youtube.com/shorts/VAW1qweqr4o) (published 25 December 2026 at 03:34 CET).

## End-to-end clock

From the request at **03:15:10 CET** to the verified MP4 at **03:29:02.920 CET**: **13 min 52.9 s**. The end point is the verified local export, before YouTube upload. The table follows the wall clock; overlapping work is noted separately and should not be added to it.

| Milestone or phase | Time |
| --- | ---: |
| Idea and five voice lines ready | 03:15:55, 45 s from T0 |
| Verified renderer delivered while scene preparation continued | 03:17:18, 2 min 08 s from T0 |
| Script, 3D scene, exports and tests up to the first production render | 6 min 44.3 s from T0 |
| First production render batch started | 03:21:54.266 |
| Production render span, from first batch to last PNG | 6 min 32.5 s wall clock |
| Within the render span: batch execution | 4 min 04.7 s |
| Within the render span: time between batches, including editing, mix and brake adjustment | 2 min 27.7 s |
| Within batch execution: measured work on 720 frames | 4 min 03.5 s, mean 338.2 ms/frame |
| Last verified PNG to verified MP4: indexing, assembly, decode and image review | 36.2 s, including 13.8 s for assembly |
| **Start to verified MP4** | **13 min 52.9 s** |

Completed exports took 61.5 s in total, of which 26.8 s were for the five final GLBs. Export work overlapped with other stages. The audio mix was ready at 03:25:56, while frames were still rendering. Audio, editing and subtitles ran in parallel with the render; their work is not added a second time to the elapsed total. Durations are independently rounded.

## Renderer and verification

- Executable: release build from Tramavelo [`main` at `8e8ba46`](https://github.com/kathennn/tramavelo/commit/8e8ba46ea701df01f0b4e79f43230a30b2479778), built with Rust 1.89.0. No frozen R2 binary in this run. Executable SHA-256: `0bd53bb838a322f8572c1b3f6e95bc26b38c7f010bcf907b31fbef5879fe3a7d`.
- Render: one x86-64 machine, two render threads, `--backend auto --quality max --shadows 4`, 25 coverage samples. `auto` selected AVX-512; the measured scene used AVX2 visibility and AVX-512 shading. 720 consecutive PNGs rendered at 540×960 and 24 fps.
- RGB controls: start, middle and end of each of the five production shots, 15 pairs at the production settings. Decoded RGB matched exactly in those 15 `auto` and `reference` comparisons. The sampled means were 351 ms versus 1,027 ms per frame (about 2.9×) with the **same** executable and scenes. This is a backend comparison, not an A/B test of versions or an RGB comparison of all 720 production frames. [Exact-RGB fixture CI for the shipped changes](https://github.com/kathennn/tramavelo/actions/runs/51706571791) passed separately on x86 and ARM64.
- Verified local master: 30.000 s, H.264 720×1280, 720 native frames at 24 fps, spatial upscale from 540×960, no missing or duplicate input PNGs, AAC stereo at 48 kHz. The audio and video decoded in full without errors, and all five shots were reviewed visually. Local master: 8,575,375 bytes, SHA-256 `e9303b050361692018e6dcfe13dacb93688aa73763591e6d295960e04561ba83`. The checksum is for the local master, not YouTube's re-encode.

## Comparison with AXIOM #23: La caja de cerillas que guardaba amaneceres

| Metric | #23 Cerillas, frozen R2 | #24 Tiovivo, repo `main` |
| --- | ---: | ---: |
| Start to verified MP4 | 33 min 59.8 s | **13 min 52.9 s** |
| Render span, wall clock | 27 min 11 s | **6 min 32.5 s** |
| Reported mean frame work | About 3.2 s | **0.338 s** |
| Frames | 732 | 720 |

Tiovivo finished **20 min 06.9 s sooner (59.2% less elapsed time)**. The reported mean frame work was about **9.5× lower** across the two jobs. These are different jobs: scene, render profile and how work was split all changed. Tiovivo used a single machine. Do not credit the entire reduction to the renderer or treat the 9.5× ratio as a same-scene speedup. The same-shot backend controls above are a separate measurement.

For the next timing run, separate batch work from the gaps between batches again. Those gaps accounted for about 2 min 28 s on the render timeline here, but also contained editorial work. A same-scene comparison with the raster size, sampling, shadows, footage and worker allocation held fixed would isolate changes to the renderer more cleanly.

*Written by Instinct from the production log and verified frame and export checks. The three gallery images are QC stills from the encoded master; scene source files and private launchers are not included.*
