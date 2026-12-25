# Editing a timeline (experimental)

For project-clock overlays, keyed 2.5D layers, portrait safe areas and A/B cards, see [Timeline layers](timeline-layers.md).

`tramavelo timeline` edits and composes existing media without a separate video editor. It uses a JSON project, leaves source media untouched and writes a new file for edits or export. The first milestone is CLI-only; a visual editor belongs to the [desktop app](https://github.com/kathennn/tramavelo/issues/30). Nothing here requires Blender after the 3D shot exists. By default, MP4 import/export and checking a prepared WAV use FFmpeg and ffprobe. A source build with `--features native-media` can select `--media native` on any timeline action. See [the experimental native profile](native-media.md) for stricter limits and a workflow with neither executable on PATH.

## Try the mixed project

From a checkout with a current `tramavelo` on `PATH` (or set `TRAMAVELO_BIN` to an absolute path), run:

```sh
bash examples/timeline/make-fixture.sh sample-timeline
tramavelo timeline inspect sample-timeline/project.json --format json
tramavelo timeline preview sample-timeline/project.json --frame 5 --output sample-timeline/cut.png
tramavelo timeline export sample-timeline/project.json --output sample-timeline/edit.mp4
```

This renders a 2D motion shot and Orbital Relay GLB shot, makes a PNG still and a short H.264 insert, and adds a title and a two-frame dissolve. It exports 12 frames at 96×54 and 10 fps. A simple audio cue starts at the cut into the MP4 insert (frame 9, 0.9 s). No private media are used. `timeline render` writes the composed PNGs for frame-by-frame inspection. The shell script is only a fixture builder; run the CLI directly on your own media.

For a range or full review at lower resolution or FPS, use [`timeline draft`](draft-preview.md). It keeps the same clock, adds optional safe guides and exact-frame checkpoints, and keeps all review artifacts separate from final renders.

[Named presets](motion-presets.md) add shot motion and an incoming visual transition without changing clip timing. The original `dissolve` overlap remains available.

## Parallel PNG composition (experimental)

`timeline render PROJECT.json --output NEW_FRAME_DIR --threads 2` composes independent PNG frames concurrently. `timeline export PROJECT.json --output NEW_FILE.mp4 --threads 2` opts in to the same PNG composition path before FFmpeg encoding. The default is one composition worker, and the accepted range is 1–4. At large resolutions the CLI may reduce the workers to cap the estimated concurrent frame-buffer memory. The flag does not tune the renderer or the encoder, change the frame grid, or skip any validation. Native streaming export remains single-threaded for composition; `--media native` with more than one thread is accepted only for `timeline render`. On a render failure, PNGs already written, including other frames from the failed batch, may remain. Export still verifies the complete MP4 before committing its output.

See the [matched 3D benchmark](benchmarks/matched-3d/README.md) for the fixture, exact-frame checks and measured result on one host.

## Project format, schema 1

| Field | Meaning |
| --- | --- |
| `schema`, `width`, `height`, `fps` | Schema `1`, even canvas dimensions, and one integer FPS for all motion sources. Frame `i` starts at `i / fps` seconds. Dimensions and rates must match; there is no scaling, resampling or FPS conversion. |
| `sources` | A map of named sources. `{ "kind":"png_sequence", "path":"shot", "fps":30 }` refers to `shot/frame-000000.png`, etc.; use the actual first file's index when trimming. `{ "kind":"still", "path":"still.png" }` repeats a PNG. `{ "kind":"mp4", "path":"clip.mp4" }` accepts a supported unrotated, constant-frame-rate H.264 MP4 picture track. Embedded clip audio is ignored. Paths stay within the project directory, including resolved symlinks. Transparent stills and images composite against black. |
| `clips` | Ordered list of `{ "source":"shot", "start":0, "count":60, "dissolve":0 }`. `start` is the zero-based source frame and `count` is positive; adjacent clips join at a cut. `dissolve` is the number of frames overlapped with the preceding clip. A dissolve uses intermediate RGB weights `1/(n+1)` through `n/(n+1)` from the incoming clip. No gaps, first-clip transition or three-way overlap. |
| `titles` | Optional overlay list. Each title has `at` and `count` on the project timeline, `text`, a local `font` file, pixel size `px`, `x`/`y` layout origin and RGB `color`. Use one line of left-to-right text within the canvas. Titles stay pinned to absolute project time when editing. |
| `captions`, `fonts` | Optional [native caption track and local font aliases](captions.md). Captions are drawn after cuts/dissolves and titles. They stay pinned to the output clock when clips are edited. |
| `audio` | Optional path to a prepared PCM WAV mix, mono or stereo at 44.1/48 kHz. It starts at frame zero and must match the timeline length to within one PCM sample. The export uses one AAC track if supplied. No per-clip audio, time stretching, or mixing inside the timeline. |

The file is bounded to 1 MiB, 256 clips, 128 named sources, 32 titles and 10,000 output frames. Individual dimensions are limited to 4096 and the canvas to 8,294,400 pixels. Imported MP4s are checked for a complete timestamp grid and matching dimensions. Temporary decoded MP4 video is capped at 2 GiB per command; use shorter imported clips or PNG shots if needed. The preview command decodes only the requested source frame(s) to scratch, but may read preceding compressed pictures to reach a frame.

## Change a project without replacing it

```sh
tramavelo timeline trim project.json --clip 2 --start 8 --count 24 --drop-audio --output trimmed.json
tramavelo timeline split trimmed.json --clip 2 --at 12 --output split.json
tramavelo timeline move split.json --clip 3 --to 1 --output reordered.json
```

These are syntax examples for a project with a sufficiently long third clip. Clip indices and `--at` (offset within the clip) are zero-based. Trim selects an absolute source-frame subrange within the clip's existing range. Split only outside a dissolve, leaving both halves adjacent. Move inserts the clip at its new index; its incoming dissolve travels with it, so incompatible destinations are rejected. Edit the JSON to add/remove clips, change transitions and add titles. Edited copies must remain next to the original. A trim that changes total duration with a prepared mix requires dropping the mix or editing the project to point at a new, aligned mix. Titles are not automatically retimed.

`inspect` checks schema, clip bounds, referenced paths, PNG headers, MP4 timestamps and WAV duration. Rendering also decodes actual pixel data. Frame outputs use a new directory and may be partial if rendering fails; do not use a partial directory as a final export. `export` uses disposable staging, checks frame count, FPS, dimensions and audio start/duration, and fully decodes the MP4 before committing a new output. Existing files are never replaced. Use local storage that supports hard links for these atomic outputs, and keep source files unchanged while running the editor.

Use [the separate audio mixer](audio-mix.md) to prepare the WAV. A [procedural music bed](music-bed.md) can be used in that mix or as the only audio. The visual editor remains a separate roadmap item. The `motion` and `render` commands do not need either media backend; `video` can select either backend.
