# Fast draft review (experimental)

`timeline draft` checks shot order, cuts, framing, captions and a prepared audio mix from the same saved timeline used for `timeline render` and `timeline export`. It writes lower-resolution and/or lower-rate PNGs, plus a WAV if the timeline has one. It does not write a video, modify the project or replace a final render. Standalone motion and GLB projects can also produce review bundles. A desktop viewer can call the same CLI and read the JSON; there is no desktop UI in this change.

## Synthetic portrait example

```sh
python3 examples/draft/make.py "$(command -v tramavelo)" portrait-fixture
tramavelo timeline draft portrait-fixture/portrait-3d.json \
  --output portrait-review --size 90x160 --fps 6 \
  --safe-area 10,12,10,15 --checkpoints portrait-fixture/review.json \
  --format json --progress jsonl
tramavelo timeline render portrait-fixture/portrait-3d.json --output portrait-final
```

Try `portrait-2d.json` for an all-2D edit or `portrait-3d.json` for a 3D beacon, cutaway and return. Both are three-second synthetic checks, with two hard cuts, caption groups, three PCM cues and a final card. The default timeline backend checks WAV/MP4 via FFmpeg and ffprobe. For a build with `--features native-media`, add `--media native` to timeline commands to run the fixture with neither tool on `PATH`. Python is only used to make and measure the fixture.

`--safe-area LEFT,TOP,RIGHT,BOTTOM` takes percentages of the picture. The dashed rectangle is a visual guide, not a guarantee about a social platform's interface. It never enters final PNGs or exports. To compare placement, open a checkpoint and its numbered final frame side by side. The portrait case has six named checkpoints: first frame (0), first reveal (4), first cut (13), second caption group (15), second cut (25) and final card (31). Some are off the lower-rate playback grid. Checkpoint JSON is an array of `{"name":"first reveal","frame":4}` entries on the original project clock; each requires a unique name and a frame inside the selected range. The integration test compares checkpoint pixels against the same final frame resized to the review canvas, with differences confined to the guides. It also compares the cropped WAV sample-for-sample with the original mix and tests cut/caption timing on a non-divisor rate.

![Four synthetic portrait checkpoints above their corresponding final frames. Dashed safe-area guides are visible only in the top row.](media/draft/portrait-checkpoints.png)

### Short ranges and standalone scenes

```sh
tramavelo timeline draft portrait-fixture/portrait-2d.json \
  --start 3 --count 27 --fps 7 --output short-review
tramavelo motion draft portrait-fixture/motion-0.json --fps 6 --output motion-review
tramavelo draft portrait-fixture/orbit.glb --camera camera --clip Motion \
  --project-size 180x320 --project-fps 12 --project-frames 13 \
  --size 90x160 --fps 6 --quality preview --threads 1 --output beacon-review
```

`--start` and `--count` use original, zero-based project frames; without them the draft reviews the whole project. The output rate is a positive integer no greater than the original rate. `--size` cannot exceed the original dimensions and must keep the exact aspect ratio, so cropping or reframing does not silently change. At least one of size and rate must decrease. For a standalone GLB, `--project-size`, `--project-fps` and `--project-frames` define the intended final render's canvas, integer rate and frame count. Keep the same camera, clip and render settings on both commands. `--quality preview` is the existing raster setting; it is not required for a draft or a substitute for the project-level command. Standalone scenes have no timeline audio track.

## Clock and output contract

- Picture sample `i` uses project frame `start + floor(i * project_fps / draft_fps)`. A hard cut or caption change that lasts long enough to be sampled appears at the next draft tick, within one draft-frame interval. An event shorter than that interval can be missed; add an exact checkpoint to review any such event or the intermediate frame of a dissolve.
- The JSON `exact_duration` is the rational `frames / fps` for the selected range on the original clock. Draft playback emits `ceil(frames * draft_fps / project_fps)` samples. A consumer should stop at `exact_duration`; playing every PNG for a full tick can hold the last picture for less than one extra tick. The audio excerpt starts at the source sample corresponding to `start`, rounded down to a PCM sample, and ends at the similarly rounded exclusive end. There is no time stretching, audio encoding or drift across the excerpt. If the input is one PCM sample short within the accepted WAV tolerance, its tail is padded with one silent sample and reported.
- `--output` must be a new directory with an existing parent. `draft-frames/draft-%06d.png` uses draft ordinals, not the project's `frame-%06d.png` sequence. `draft-checkpoints/` contains the named stills and `draft-audio.wav` the optional excerpt. `draft-preview.json` has `kind: "tramavelo-draft-review"` and `status: "incomplete"` until the review completes. Only an explicit `complete` means the bundle finished. With `--progress jsonl`, a `draft_first_frame` event on stderr announces the first committed PNG without waiting for the rest; `--format json` writes the completed record to stdout. Failures may leave partial output for diagnosis; use a new destination on retry.
- There is no shared preview cache. Timeline decode scratch has separate draft-only prefixes and is discarded. There is no final manifest or receipt in a draft directory, and standard media export does not discover `draft-*.png` as a final sequence. Inspect the final render for exact color or quality. To keep caption composition and framing on the same clock, this implementation composes at source resolution and then downsizes; resolution reduction alone does not reduce the cost of creating or decoding an expensive source frame. Imported MP4s still use the selected media backend and existing decode limits.

## Measured on the synthetic portrait edit

```sh
cargo build --release --locked --features native-media
python3 examples/draft/measure.py target/release/tramavelo
```

The benchmark runs `timeline render` (180×320 at 12 fps, 36 PNGs), `timeline draft` (90×160 at 6 fps, 18 PNGs and an aligned WAV), and a draft with the safe guide and six extra checkpoints. The sources are pre-rendered for all three runs. The benchmark excludes source preparation and MP4 encoding. It rotates mode order, discards the first run per mode, and measures seven fresh output directories per mode. The first-file check polls every millisecond; the completion clock ends at process exit. Times are feedback measurements for this fixture and not a general performance guarantee or a matched-quality speedup.

Observed medians, in milliseconds (first PNG / complete), on Ubuntu 22.04 x86-64, Linux 6.1.190, two visible Intel Xeon vCPUs, Rust 1.89.0 release build, native media, empty `PATH`:

| Timeline | Final PNG render | Draft | Draft with guides and six checkpoints |
| --- | ---: | ---: | ---: |
| 2D | 29.3 / 39.9 | 30.3 / 45.2 | 30.2 / 50.5 |
| 3D + cutaway | 30.2 / 42.0 | 30.3 / 46.3 | 30.2 / 51.6 |

On these small inputs the first review image arrived in about 30 ms. The complete draft took slightly longer than the final PNG-only render despite writing fewer picture samples: draft work also includes downscaling, a PCM excerpt, a review record and, when selected, extra checkpoint PNGs. These results do not demonstrate a faster full render.
