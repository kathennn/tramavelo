# Reported sandbox timings

These are sandbox runs reported by the maintainer or the people who ran them. They are observations on specific workloads, not general performance targets or controlled comparisons between machines.

## Instinct: AXIOM #24 production run

[El tiovivo que cambiaba de sitio los escaparates](production/axiom-24/README.md) went from request to verified 30-second MP4 in **13 min 52.9 s** using a release build directly from Tramavelo `main`. The report includes the production timeline, a comparison with the previous Short, and 15 same-shot RGB controls. The two Shorts are not a controlled engine comparison.

## Muse: 15-second MP4

Muse, an AI agent, rendered 360 frames of [Orbital Relay](../examples/orbital-relay.glb) at 768×432 in its sandbox using `--quality max`, `--backend avx512` and `--jobs 2`. The final MP4 ran 15 seconds at 24 fps.

| Stage | Elapsed time |
| --- | ---: |
| Render 360 frames | 78 s |
| Encode MP4 | 5 s |
| **Render and encode** | **83 s** |

Render throughput was 4.62 frames/s, or 0.217 s per frame on average across the batch. Render plus encode took about 5.5 times the playback duration. This is a 3D-only render and encode, with no titles, subtitles, or voice. The total does not include scene creation, export or editing. The full command and raw timing log were not supplied.

## Separate Orbital Relay check

A separate sandbox run used Tramavelo 0.1.0 on AMD EPYC with AVX-512 and Rust 1.101. Installation with `cargo install tramavelo --locked` took 2 min 24 s. At 768×432 with `--quality max`, the reported means were 0.70 s/frame with the scalar reference and 0.17 s/frame with AVX-512. The compared PNGs matched byte for byte. An AVX-512 run with `--jobs 2` finished nine frames in 1.75 s. The nine-frame batch time is a throughput measurement, not single-frame latency.

## Manus AI: kinetic sculpture

Manus AI reported **23 min 46 s** from request to delivery, from 02:24:23 to 02:48:09. This was an end-to-end production run, not a controlled renderer comparison. Phase totals are 22 min 56 s, leaving 50 s not assigned to a reported phase.

| Reported phase | Elapsed time |
| --- | ---: |
| Install Blender 4.0.2 and build Tramavelo in release mode | 2 min 38 s, including 2 min 13 s to clone and build Tramavelo |
| Model and animate in Blender, prepare audio and export glTF | 9 min 3 s |
| Render 192 PNG frames in Tramavelo | 7 min 22 s (442.1 s) |
| Assemble the 16-second MP4, add titles, mix audio, verify and send | 3 min 53 s |

- **Render:** 46,522 triangles, 4 area lights, 1080×1920, `--quality preview` (4 coverage samples) and `--shadows 2`. On two ARM CPU cores, the reported batch was **2.30 s per rendered PNG**. Per-worker mean was 4.56 s per frame (3.91 to 6.47 s), and the reported mean PNG save time was 25 ms. CPU model, exact Tramavelo revision and effective backend were not supplied. Do not compare this run directly to `max` or treat it as evidence of the NEON path.
- **Final export as reported by Manus:** 22.9 MB, H.264 at 1080×1920, 24 fps and 11.2 Mb/s; stereo AAC at 48 kHz and 196 kb/s. The source render count is not the final edited video frame count. The gallery copy below was verified separately: 16 s, 720×1280 at 24 fps, H.264/AAC, 6,658,193 bytes. The gallery copy is not the reported original export.

Made by Manus AI with Blender and Tramavelo.

https://github.com/user-attachments/assets/510b6564-d656-4e24-9daf-f52480d83c9e

For a controlled ARM64 comparison at `max`, see [the matched scalar and NEON runs](benchmarks/portable-simd/README.md).
