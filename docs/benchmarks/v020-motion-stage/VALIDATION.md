# Motion Stage Textured validation

The integration build combines the three performance commits through `fb6d198` with main at `1837b15` (area-light shadows). A clean package build used Rust 1.101.0, portable release flags, Linux x86-64, one exposed Intel Xeon core with two hardware threads. The baseline is portable release `1ec0eb4` in scalar `reference` mode. See [pinned fixture commands](README.md), [per-frame results](results/integrated-avx512-gate.json), and [previous parity and video runs](results/prior-synthetic-summaries.json).

## 540×960 acceptance gate

Each candidate run renders frames 0–47 consecutively at 24 fps, max quality (25 coverage samples), shadow setting 4, two workers, one frame in flight, identical lights and built-in display transform. The original reference renders those frames in three 16-frame chunks for process time limits. Decode PNGs to RGB rather than comparing file compression. The AVX-512 request uses AVX2 visibility and AVX-512 packet material shading on this workload.

| Run | Batch wall | Wall per PNG | Individual p95 | Peak RSS | Different RGB pixels |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 42.072 s | 0.876 s | 0.910 s | 162 MiB | 0 / 24,883,200 |
| 2 | 41.998 s | 0.875 s | 0.905 s | 179 MiB | 0 / 24,883,200 |
| 3 | 42.029 s | 0.876 s | 0.907 s | 171 MiB | 0 / 24,883,200 |

Median **0.876 s/PNG**: passes the 1.0 target on this fixture, not the 0.5 stretch. The earlier AVX2 build (`fb6d198`) gave three 48-frame runs at 0.984 / 0.980 / 0.976 s/PNG with two frames in flight, exact RGB and up to 308 MiB RSS. Individual p95 was about 2.02–2.05 s. One AVX2 job was about 1.04 s/PNG on six sampled frames; adding jobs is a throughput trade-off, not a reduction in individual-frame latency.

Records retain wall time for import/decode, pose (including skinning), geometry, lighting preparation (including shadow maps), rendering, PNG and process scope. Raster and material/display timers in the tile logs are **summed worker milliseconds**, not wall time. Current counters group geometry setup, shadow prep and material/display stages; they do not attribute a standalone timer to every texture fetch, BRDF evaluation or shadow query. Punctual-light and other unsupported packet cases can fall back to scalar shading; look at `profile_backend` rather than assuming a requested backend shaded the frame. This PR adds exact cached sRGB lookup, sampler-matched AO/ORM fetch reuse, and batched material, BRDF and visibility work. It does not lower sampling, change the color transform, or add bounce lighting.

## Other workloads

- Earlier candidate `fb6d198`: Orbital Relay and Prism Steps (12 frames each), Lattice Array stress (3), and the extended synthetic material fixture all matched old scalar RGB on AVX2 and AVX-512. The extended fixture passed spot checks at shadow settings 0–4. Lattice still took about 1.43 s/PNG on AVX-512.
- In the integration build, the shadowless area-light example from #1 is exact across all three backends against the already merged scalar version. The complete Rust 1.89 test suite passes.
- Earlier candidate at native vertical 1080×1920, six pinned poses, AVX-512, two threads and one job: **7.489 → 2.289 s/PNG**, exactly matching decoded RGB. A second job gave 2.249 s/PNG but increased p95 from 2.32 to 4.60 s and peak RSS from 143 to 308 MiB. This is not a sub-second 1080 result.

## Synthetic source to video, measured separately

These are prior candidate `fb6d198` runs, AVX-512 and one job. A Python generator supplies the GLB and lights, then Tramavelo writes frames and FFmpeg encodes H.264 (medium, CRF 18, 24 fps, two encoder threads). Resolution, FPS and count were verified. Inter-stage checks took under 1 ms each. No Blender authoring/export, audio, cuts, editorial work, or real production waits are included; the MP4 does not serve as the RGB oracle.

| Size | Frames | Generate | Render + PNG | Encode | Wall to MP4 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 540×960 | 48 | 0.226 s | 42.499 s | 1.125 s | 43.851 s |
| 1080×1920 | 24 | 0.213 s | 54.138 s | 1.910 s | 56.261 s |

![Motion Stage Textured synthetic sample, scaled from a native frame](motion-stage-sample.jpg)
