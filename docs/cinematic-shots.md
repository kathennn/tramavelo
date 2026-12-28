# Cinematic 3D shots (experimental)

One original 3D set, three portrait shots: a first-person reveal past a foreground flag, a wide push-in and a close-up of the beacon. The camera moves inside the scene. No image is cropped or stretched to mimic a camera move.

| Shot | Frames | Original examples |
| --- | --- | --- |
| First-person reveal | `0..8` | [Frame 0, foreground flag](media/cinematic/reveal.png), [frame 7, flag clears the plinth](media/cinematic/revealed.png) |
| Wide push-in | `8..15` | [Frame 8, cut to the set](media/cinematic/wide.png) |
| Close-up | `15..24` | [Frame 15, warm](media/cinematic/warm.png), [frame 17, cyan](media/cinematic/close.png), [frame 23, green](media/cinematic/finish.png) |

## Try the original fixture

Run these commands from the repository root with `tramavelo` on your PATH. The output paths must be new.

```sh
mkdir -p /tmp/tramavelo-cinematic
cp examples/cinematic/stage.json examples/cinematic/sequence.json /tmp/tramavelo-cinematic/
cd /tmp/tramavelo-cinematic
tramavelo scene build stage.json --output beacon.glb
tramavelo scene sequence inspect sequence.json --format json --frame 17
tramavelo scene sequence expand sequence.json > expanded-framing.json
tramavelo scene sequence preview sequence.json --frame 17 --output close.png
tramavelo scene sequence render sequence.json --threads 2 --output frames
```

`inspect` lists the shot ranges. With `--frame`, it also reports the actual camera matrix, vertical FOV, aspect, source time, exposure and light overrides at that frame. `preview` renders that one frame. `render` writes `frame-000000.png` onward using the same sampler and renderer. The bundled example is 360×640 at 6 fps, 24 frames. It is a fixture, not an episode or quality guarantee for other scenes.

## Edit the sequence

Use the [example project](../examples/cinematic/sequence.json) as a starting point. Schema 1 takes one self-contained local GLB, sized output and an integer project FPS. Each shot names a perspective camera in the GLB. Every shot starts at the end of the previous one and owns a half-open interval: frame 7 belongs to the reveal and frame 8 to the wide shot. There is no blend across cuts.

A `source` selects a GLB animation by name and its first sampled frame at the project FPS. A shot-local frame `i` samples `(start_frame + i) / fps` seconds from the clip's first timestamp. With no `source`, the GLB starts in its rest pose. The fixture explicitly continues `Signal` at source frames `0`, `8` and `15`. The renderer rejects samples beyond the source clip instead of looping or stretching it.

For framing, use `push_in`, `reveal` or `object_close_up` as a starting point. Set a world-space `position` and `look_at` target, vertical `fov_deg`, and optionally `strength` and `easing`. For fine control, use `expand` and copy the entry under `framing_by_shot` into that shot's `framing` field. The expanded `keys` are editable: move the camera, change its target or lens, or choose easing for each outgoing segment. Start keys at local frame 0 and keep them in increasing order; the last key holds. Leaving framing out keeps the GLB's authored camera pose or animation. The project derives the horizontal field of view from its canvas aspect, keeping the selected vertical FOV rather than stretching the image.

## Light and exposure

Use `lights` to key the existing punctual lights by name. Each key sets linear RGB and intensity. Easing is applied from that key toward the next one (`hold` keeps the old value until the exact next key). In the fixture, frame 15 starts warm; frame 17 snaps to a brighter cyan and the light eases toward green by frame 23. This changes direct illumination, not the light housing's material or its emissive color.

Set a project `exposure_ev` and, when needed, a shot `exposure_offset_ev`. The two values add in EV, then scale the renderer's reference exposure by `2^EV`. The result is fixed per shot, so a cut cannot trigger automatic exposure or a gradual correction. The preview and sequence export use the same fixed balanced CPU renderer. No indirect-light simulation, path tracing, animated emissive materials, audio, MP4 packaging or posting is included.

## Quality and worker options

`scene sequence preview` and `scene sequence render` take `--quality
preview|balanced|max` (4, 9 and 25 coverage samples) and `--threads 1..8`. The
default stays `balanced` with one worker, so an existing project renders the
pixels it always did. Structured output reports `render_options` with the
effective quality, coverage samples, worker count and requested backend, and
each sampled frame reports its own `coverage_samples` and the backends that ran.

Measured on this machine (sandbox CPU, two cores), the bundled 24-frame,
360x640 beacon sequence at `balanced`:

| Workers | Wall time | Time per frame | Output |
| --- | --- | --- | --- |
| 1 | 2.523 s | 105 ms | reference |
| 2 | 1.301 s | 54 ms | reference |

Both runs produced byte-identical PNGs, and a `--quality balanced` preview of
frame 2 is byte-identical to frame 2 of the render.
