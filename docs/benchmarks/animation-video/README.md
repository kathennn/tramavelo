# Orbital Relay: synthetic end-to-end MP4 test

![Frame 32 of the verified Orbital Relay workflow demo](orbital-relay-workflow.png)

[Download the 2-second MP4](orbital-relay-workflow.mp4?raw=true) · [Raw timings](timings.json) · [CLI workflow and recovery](../../usage.md#resumable-animation-and-video)

One recorded run on a sandbox exposing two Intel Xeon logical CPUs (x86-64), using a portable release build with Rust 1.89.0, two render threads, one frame in flight, the scalar `reference` backend, BALANCED (9 coverage samples), and shadow setting 2. A generated scene with no private inputs: 48 consecutive frames from Orbital Relay's `Motion` clip at 640×360 and 24 fps. No audio, subtitles, or editing. FFmpeg 8.1.3 with libx264, verified 640×360 H.264/YUV420p, 48 frames, 24/1 fps, 2.000 s. A separate full decode check also succeeded.

| Stage | Wall time |
| --- | ---: |
| Prepare and export synthetic GLB and lights | 61.396 ms |
| Handoff before render | 0.002 ms |
| Render command, including PNG writes and receipts | 6,134.828 ms |
| Handoff before video | 0.145 ms |
| Video command, preflight through verified publish | 196.725 ms |
| **Start to verified MP4** | **6,393.097 ms** |

The 196.725 ms video command includes 5.913 ms of preflight, 180.108 ms from starting FFmpeg through encoder exit, and 8.991 ms for the ffprobe check. The remainder includes command startup and output publication. The handoffs were scripted, so they include no queue or human wait. The export used the bundled Python generator, not Blender; these numbers exclude installation, compilation, design/modeling, playback verification and delivery. They are not a prediction for production scenes, other hosts, or Blender export.

To reproduce from the repository root with FFmpeg, ffprobe and Python 3 on `PATH`:

```sh
cargo +1.89.0 build --release --locked
python3 docs/benchmarks/animation-video/run.py target/release/tramavelo orbital-test-run
```

The output directory must be new. It contains the raw timing JSON, generated GLBs and lighting settings, the rendered frames with their manifest/receipts and the verified MP4. Separately, `TRAMAVELO_REQUIRE_FFMPEG=1 cargo test --locked --test animation` verifies a genuinely interrupted run against a clean one byte for byte, checks missing/corrupt frames and an empty FFmpeg path, and exercises actual encoding and decoding. The exact RGB tests for existing scenes still compare the PNG renderer, not the lossy H.264 export.
