# Named motion presets (experimental)

Use `tramavelo presets list --format json` for the schema-1 catalog. It returns the supported names, settings and target for each preset. The CLI and saved projects use the same catalog. A desktop frontend can read this catalog when it exists; this change does not add a desktop UI, native 3D camera paths or plugins.

## Try the synthetic portrait project

```sh
tramavelo presets list
python3 examples/presets/make.py "$(command -v tramavelo)" preset-fixture
tramavelo presets expand preset-fixture/presets.json --output preset-fixture/editable.json
tramavelo timeline inspect preset-fixture/named-timeline.json --format json
tramavelo timeline render preset-fixture/named-timeline.json --output preset-final
```

The example uses [an original scene](../examples/presets/motion.json) with different reveal distances on two 2D layers, a brief object punch, two card entrances, a manually selected A-card emphasis, and an exit. The synthetic timeline joins the motion scene to 3D beacon renders using a slide and a dissolve. Its 36-frame, 12 fps edit keeps the same clip starts (0, 13, 25), audio and captions as the unmodified fixture. The example shows 2D compositing over rendered frames, not an authored 3D camera path. Python builds the fixture only; the renderer works directly with saved projects.

![Synthetic portrait samples: parallax reveal, object punch, A-card emphasis, card exit, and three samples across a slide plus the midpoint of a dissolve between 2D and 3D renders.](media/presets/portrait-preset-checkpoints.png)

## Layer presets

Add `presets` to any normal [motion layer](motion-2d.md), including groups, shapes, images and text:

```json
{"presets":[
  {"schema":1,"name":"card_in","duration_ms":280,"direction":"down","distance_px":24,"easing":"out"},
  {"schema":1,"name":"winner_emphasis","offset_ms":650,"duration_ms":360,"scale":1.12}
]}
```

| Names | Effect |
| --- | --- |
| `fade_in`, `fade_out` | From zero to authored opacity, or from authored opacity to zero. |
| `slide_in`, `slide_out`, `pan` | Move from an offset to the authored pose, or from the authored pose to that offset. `direction` sets the side of the offset. |
| `zoom_in`, `zoom_out` | Scale around the layer's authored local origin and hold the final pose. |
| `parallax_reveal` | Fade while translating from an offset. Apply to separate layers at different distances for a depth-like reveal. |
| `card_in` | Fade and translate; defaults to entering from below. |
| `object_punch_in`, `winner_emphasis` | Scale up at the midpoint, then return to the authored pose. Use `winner_emphasis` on the selected card; the renderer does not count votes. |

- Each preset needs `schema: 1`, a `name` and `duration_ms` (2–120,000). `offset_ms` defaults to zero and is relative to the layer's `start_ms`. Presets must be ordered, nonoverlapping and fit before the layer or project ends. A layer can use up to 16 presets or its normal `keys`, not both. Adjacent presets may share a boundary only if their poses agree there. With a gap, the last pose holds until the next move starts. To keep an entrance hidden before it starts, align the layer start with the entrance.
- Optional `easing`: `linear`, `hold`, `smooth`, `in` or `out`. Layer and shot defaults are `smooth`. Translating presets take `direction` (`left`, `right`, `up`, `down`) and `distance_px` (0–3840). Defaults are left and 64 px, except parallax uses 48 px and card entrance uses down and 30 px. Scaling moves take `scale` (1–4), default 1.25 for zoom, 1.18 for punch-in and 1.12 for winner emphasis. Unsupported options fail at validation. `reduced_motion: true` skips that move; the authored pose or last completed move remains in place.
- `presets expand` writes a **new scene beside the original** with ordinary editable transform keys. The synthetic example produces the same pixels before and after expansion. Editable keys are in scene milliseconds. Existing projects with handwritten keys, and imported per-frame vector samples, do not need to change.

## Timeline shot moves and transitions

Add `motion` to a clip to transform its composited picture, or `transition` to an incoming clip to apply a visual join. The same fields work with PNG sequences, stills and supported MP4 clips. The `clip.start` in this example chooses a source frame; motion `offset` is counted separately from the start of the placed clip:

```json
{"source":"beacon","start":2,"count":24,
 "transition":{"schema":1,"name":"dissolve","frames":5},
 "motion":{"schema":1,"name":"object_punch_in","offset":8,"frames":7,"scale":1.18}}
```

- **Shot moves:** `pan`, `zoom_in`, `zoom_out`, `object_punch_in`. The window is `offset` (zero by default) plus `frames` (2–600; punch-in needs at least 3). It must fit inside the clip. Pan uses direction and distance (default left and 32 px); zoom and punch-in use scale (default 1.25 and 1.18). It samples the picture with bilinear interpolation, zooms around the canvas centre and extends edge pixels on a pan; it does not invent image area or move the camera. Before the window the picture is unchanged; after it the last pose holds. Trim and split before applying a shot preset, or remove and reapply it when changing the clip range.
- **Transitions:** `dissolve`, `slide`, `dip_to_black`. The first transition frame uses the previous clip's last composited shot picture; the last transition frame uses the incoming shot. Intermediate frames mix, reveal or dip between them. A slide accepts `direction` (left by default); omitting `easing` gives linear progression. The transition uses 2–600 frames at the beginning of the incoming clip. It cannot be on the first clip, run into a subsequent legacy dissolve, or be combined with the same clip's legacy `dissolve` overlap. That older field still changes duration through overlap. Named transitions do **not** change clip lengths or shift untreated cuts.
- For clips, `reduced_motion: true` disables that preset: original picture for a shot move, ordinary hard cut for a transition. Titles, captions and audio still follow the unchanged project clock. Shot motion is evaluated before transitions; titles and captions are drawn on top of the result. `timeline inspect --format json` exposes the saved specifications and exact clip start frames. The experimental [native media backend](native-media.md) keeps its own MP4 limits.
