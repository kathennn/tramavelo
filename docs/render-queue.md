# Serial render queue (experimental)

`tramavelo queue` stores several local render jobs in one JSON file and runs them one at a time in the specified order. This is separate from parallel workers inside a render. There is no daemon, network scheduler, desktop queue, arbitrary command execution, version publication or upload.

## Queue two projects

From a checkout, with a current binary on `PATH`:

```sh
tramavelo queue init renders.json
tramavelo queue add renders.json --kind motion \
  --project examples/presets/motion.json --output motion-result --frames '0..=11'
tramavelo queue add renders.json --kind glb --project examples/orbital-relay.glb \
  --camera Camera --clip Motion --frames '0..=11' --fps 12 --size 192x108 \
  --quality preview --output beacon-result
tramavelo queue move renders.json --job 2 --to 0
tramavelo queue list renders.json
tramavelo queue run renders.json --on-failure continue --report run-report.json
tramavelo queue report renders.json --format json
```

Positions are zero-based; job IDs stay stable through reordering. `queue cancel --job ID` cancels only a queued job, and `queue retry --job ID` requeues a failed, interrupted or canceled job. Only one process may change or run a queue at a time. Another process can read it while a render runs. Use a local filesystem that supports file locks, atomic renames and hard links; do not share one queue across hosts. Leave the adjacent `.lock` file in place while any process may use the queue.

## Inputs and outputs

| Kind | Job settings | Result in the requested output directory |
| --- | --- | --- |
| `motion` | Motion JSON; optional inclusive `--frames A..=B` and `--threads` (default 1). | `frames/` with PNGs. |
| `timeline` | Timeline JSON; optional `--media ffmpeg` (default) or `--media native`. | `frames/` with composited PNGs. |
| `mp4` | Timeline JSON; optional `--media ffmpeg` (default) or `--media native`. | `render.mp4` after the timeline export checks it. |
| `glb` | GLB; `--frames` (default `0..=0`), `--fps` (24), `--size` (720×1280), optional `--camera`/`--clip`, `--quality` (`max`), and `--threads` (1). | `frames/` with PNGs, the verified render manifest and frame receipts. |

The native media choice requires a build with `--features native-media`. The queue records explicit job settings and resolves project and output paths when you add the job. The project must already exist; the output's parent must exist, and the destination must not. Before starting each job, the queue checks the stored input and destination again. Render-specific validation may still find missing source assets or an invalid project. A queue is a list of **paths**, not a frozen copy of project files; keep sources stable during a render. To change a completed job, add a new job with a new destination.

A job renders in a private staging directory beside its destination. Only after successful rendering and verification appropriate to that mode does it reserve an entirely new output directory and move in the completed artifact. The queue receipt is published last. An existing file, directory or symlink blocks publication and is never replaced. If interrupted during the final commit, the destination may be reserved but not have a receipt. Inspect it before moving it aside or choosing another output; the queue does not erase or attempt to reuse an unverified destination.

## Failures and recovery

- `--on-failure stop` is the default. A failed job ends that invocation and leaves later jobs queued. `--on-failure continue` advances to the next job after a failure. Either returns a nonzero exit code when that run attempted a failed job, and neither replaces already completed results.
- Interrupt the queue process to stop a running job. The engine runs in that process and no second queue run can acquire the same lock while it is still active. When the lock becomes available, the next write detects an interrupted attempt and records it. `queue list` and `queue report` also identify an abandoned running state in their read snapshot. A complete matching receipt can recover a finished commit after interruption instead of restarting it.
- `queue retry QUEUE.json --job ID` defaults to a fresh staging directory, including for motion, timeline and MP4 jobs. For a GLB job with surviving frames, add `--verified-resume` to require the ordinary managed render checks against the same binary, inputs, settings and frame receipts. A mismatched PNG or manifest fails the attempt; it is not silently reused. Omit the flag to retry into fresh staging. The visible output directory is never the resume source.
- `queue run --report NEW_REPORT.json` writes a versioned report with job IDs, original paths, resolved settings, states, elapsed milliseconds, output paths and errors. `queue report --format json` reads the current queue state without needing the report file. An interrupted attempt has no exact elapsed time, so that field is `null`. Per-attempt JSONL logs expose start, visible PNG counts when rendering frames, and completion or failure. A failed preflight can have no render log; the error remains in the run report. MP4 export logs stage start and completion, not individual encoded frames. Kept staging folders hold logs and may hold failed frames; remove them manually only after all queue processes stop and once you no longer need their logs or verified resume data.

The tests exercise motion and timeline jobs across separate CLI invocations, check both failure policies, preserve previous outputs after missing inputs and collisions, kill a render after it writes a frame, reject a mismatched frame on verified resume, and exercise native MP4 from a build with external tools absent from `PATH`.
