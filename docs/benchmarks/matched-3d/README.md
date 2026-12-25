# Matched 3D short: parallel timeline composition

On this host, composing a synthetic 96-second portrait short with two timeline workers reduced the median measured render-to-verified-MP4 time from **22.48 s to 20.33 s (9.57%)**. This meets the target agreed before accepting the change: at least 8% less median wall time on the matched fixture, with no pixel, track, timing or verification changes. It also meets the original absolute reference threshold of 20.61 s. This is an opt-in improvement in **timeline composition and PNG output**, not a faster rasterizer or an estimate for a production job.

## The frozen input

The portrait fixture is 720×1280 at a fixed 12 fps: 96 seconds and 1,152 frames. It uses four synthetic camera/lighting variants of an animated 3D prop, two stills, reused shots, hard cuts, a dissolve, three types of title, Spanish phrase captions, and a prepared PCM mix of Pico narration, a quiet tonal bed and cue effects. There are 98 distinct source renders, including two stills; the timeline repeats short segments on purpose. A second diagnostic fixture uses the same approach at 180×320, 16 seconds and 192 frames. These are reusable development fixtures, not finished episodes, private media or a claim of editorial quality. The [included font notice](../../../examples/motion/OFL.txt) and [Pico voice provenance](../../../vendor/pico/PROVENANCE.md) apply.

## Results

Measured December 25, 2026, on a Linux 6.1.190 x86-64 VM bound to two logical Intel Xeon CPUs, roughly 2 GiB RAM, local ext4, Rust 1.89.0, release build with `native-media` enabled but the **FFmpeg** route selected (FFmpeg 8.1.3, libx264 `veryfast`, CRF 18, yuv420p and AAC). The GLB passes used two renderer threads, one frame job at a time, `max` quality, 25 coverage samples and shadow setting 2. `--backend auto` selected AVX-512 mode; the fixture's actual reported visibility path was AVX2 and shading was scalar. The compositor used one thread before, two after. Same 2-CPU budget, no increase to encoder threads or change to its settings. See the [individual machine-readable measurements](measurements.json) for hashes and times.

| Seconds, median of three portrait runs | Serial | Parallel |
| --- | ---: | ---: |
| Four short GLB batches and two stills, process wall | 9.728 | 9.751 |
| GLB decode/scene load, within those batches | 0.0014 | 0.0015 |
| Pose evaluation, within those batches | 0.0029 | 0.0035 |
| Raster/shading, within those batches | 9.546 | 9.562 |
| Source PNG write, within those batches | 0.153 | 0.158 |
| Timeline composition and PNG output | 4.813 | 2.605 |
| Export input preflight | 1.830 | 1.800 |
| H.264/AAC encoding and muxing | 5.477 | 5.562 |
| Export metadata verification | 0.011 | 0.011 |
| Independent track probe and full audio/video decode | 0.505 | 0.510 |
| **Total wall, through verified export** | **22.484** | **20.332** |

Timing ranges: portrait serial **22.399–22.507 s**, parallel **20.227–20.491 s**. Diagnostic median was **0.998 → 0.951 s (4.74%)**. The individual stage medians, nested measurements and total are not additive. Total also includes the timeline preflight and process overhead. Composition plus PNG output accounts for the measured saving (45.9% lower stage time); job setup, decoding, raster/shading and encoding are not claimed as wins.

Each repetition spawned fresh processes. Repeated measurements used normal filesystem caching and a fresh output directory. A separate run per variant requested eviction of the staged input pages (`posix_fadvise`, best effort, not a cold boot and not an eviction guarantee): **22.675 → 20.444 s**. These two runs are not included in the primary medians. Authoring, generating source assets/narration, build time and human review were outside the measured window. The historical production example includes those stages and is not a comparison point for this benchmark.

## Quality checks

The before/after checks compared decoded RGB on every source picture, all **1,152** composed PNGs and all **1,152** decoded MP4 frames. They compared each MP4 presentation timestamp and frame duration, the video and audio track time bases/durations, and the SHA-256 of decoded PCM. Both MP4s were fully decoded with FFmpeg; the full file bytes also matched all repeats. The small fixture matched in all **192** frames. The MP4 was H.264 720×1280 at 12 fps with a 48 kHz AAC mono track; both tracks started at zero and spanned exactly 96 seconds. The mix positions each narration segment and cue against the same unmodified timeline. No frame was removed or reused in place of a different frame to make the target.

Review checkpoints (zero-based; scaled down for these images):

| Hook, 12 | Incoming dissolve, 289 | Close-up, 300 | End card, 1020 |
| --- | --- | --- | --- |
| [<img src="../../media/benchmark-3d/hook.png" width="180" alt="Synthetic portrait benchmark opening title and subtitle">](../../media/benchmark-3d/hook.png) | [<img src="../../media/benchmark-3d/cut.png" width="180" alt="Frame during a dissolve into the close-up">](../../media/benchmark-3d/cut.png) | [<img src="../../media/benchmark-3d/detail.png" width="180" alt="Close-up of the prop and Spanish subtitle">](../../media/benchmark-3d/detail.png) | [<img src="../../media/benchmark-3d/end.png" width="180" alt="Last synthetic benchmark card and subtitle">](../../media/benchmark-3d/end.png) |

## Reproduce

Use Python 3.10 or later, FFmpeg/ffprobe on `PATH`, local scratch space and a release binary with Pico support on Linux. Build the baseline separately at `848bf24856bed325e4cdac4c95318c4292d06e4e` using `cargo build --locked --release --features native-media`; build the candidate with the same features. Set `BASE` and `CAND` to the absolute paths of the two binaries. The script copies source files into separate fresh work directories before timing, fingerprints inputs, keeps separate output logs, and checks that the staged inputs were unchanged. Use the same two logical CPUs and avoid concurrent runs. Run the two configurations against the same generated fixture:

```sh
p=examples/benchmark-3d
python3 "$p/fixture.py" "$BASE" fixture portrait
for n in 1 2 3; do
  python3 "$p/run.py" "$BASE" fixture "serial-$n"
  python3 "$p/run.py" "$CAND" fixture "parallel-$n" --compose-threads 2
done
python3 "$p/compare.py" serial-1 parallel-1
```

`run.py` times separate `timeline render` and `video` stages so that encode and media verification can be attributed. Add `--cold-input-hint` to a separate pair, or choose `diagnostic` at fixture generation for the small control. Per-shot JSON reports include the engine's load/pose/render/PNG timings. Add `--profile-render` to a separate run to get per-frame instrumentation on stderr; don't include that run in wall-time results. Use `compare.py` on any matched pair to independently fully decode and compare every frame and audio sample. The `--threads` option is also supported by the FFmpeg-backed `timeline export`. See the [timeline guide](../../timeline.md) for its scope and safety limits.
