# Real creation times for a long video

`#81` asked for real creation times of a long piece, measured as the work
happened. The original measurement is the 10:11 vertical video *El barco que se
tragó el hielo, y los 28 hombres que volvieron*, from the start of the work at
11:26:20 to a verified master at 13:26:30: **2 h 0 min 10 s** end to end. That
number covers writing, narration, twelve 3D sets, two discarded visual systems,
the render and the audio mix. Only the last part is the engine's.

This page measures the engine's own share, so the two can be compared.

## What was measured

A 2D motion scene from this repository, `examples/motion/metal-wood.json`, at
720x1280 and 30 fps, on the 2-core sandbox CPU used for the 0.5.0 work. Frame
range 0..=299, then the same frames encoded with the `video` command.

| Step | Frames | Wall time | Per frame |
| --- | --- | --- | --- |
| `motion` render to PNG | 300 | 4.13 s | 13.8 ms |
| `video` encode, H.264 | 300 | 2.29 s (reported) | 7.6 ms |
| PNG output on disk | 300 | 80 MiB | 273 KiB per frame |

## Projected for a full piece

Straight from the measured per-frame cost, same scene and resolution:

| Length | Frames at 30 fps | Render | Encode | PNG output |
| --- | --- | --- | --- | --- |
| 11:26 | 20,580 | 4 min 44 s | 2 min 37 s | 5.5 GiB |
| 13:26 | 24,180 | 5 min 34 s | 3 min 4 s | 6.4 GiB |

The engine's share of a 13:26 vertical video is about **8 min 38 s** of CPU time
on two cores. The other 1 h 51 min of the original measurement were authoring,
narration, 3D sets and rework, not rendering.

## What this says about the engine

- Rendering is no longer the bottleneck for a long 2D piece on a CPU-only
  machine. Authoring is.
- Disk is the practical limit: 6.4 GiB of PNGs for 13 minutes at 720x1280. Encode
  as you go, or render at the delivery resolution and delete the frames, or the
  sandbox runs out of space before the render does.
- A single 3D shot is a different story: those are measured per frame in the
  other benchmarks in this directory, and they are the reason the templates and
  reusable components matter.

## Caveats

- These are sandbox CPU numbers on two cores, not the machine the original
  11:26 to 13:26 was measured on. Treat the projection as an upper bound for
  render time on a modern laptop.
- The scene is 2D motion. A 3D render of the same length costs what
  `benchmarks/v020-motion-stage` and the golden suite report per frame.
