# Sailboat hourglass: a portrait 3D fixture

A vertical scene at 720x1280 and 24 fps for tracking the quality of a real portrait short: a glass hourglass with a small sailboat on the water in the lower bulb. It is built only from this repository's own primitives, so nothing in it needs a licence.

The scene is [`examples/procedural/sailboat-hourglass.json`](../examples/procedural/sailboat-hourglass.json). Everything that shapes the film is in that file: camera positions, light positions and intensities, the turntable track, the fill levels and the keyframe times.

![The opening beat](media/v0.5.0/hourglass/opening.png)

![The close-up](media/v0.5.0/hourglass/close.png)

## The beats

One clip, `Turn`, 9.5 seconds at 24 fps, four beats:

| Beat | Time | Frames | Camera | Water |
| --- | --- | --- | --- | --- |
| Opening | 0.0-2.0 s | 0-47 | `opening` | low, `fill` 0.30 |
| Close-up of the boat and the rise | 2.0-4.5 s | 48-107 | `close` | middle, `fill` 0.45 |
| 180-degree turn | 4.5-7.5 s | 108-179 | `opening` | high, `fill` 0.62 |
| Return to the opening framing | 7.5-9.5 s | 180-227 | `opening` | high, `fill` 0.62 |

The turntable node carries the rotation: 0 at 4.5 s, 180 at 7.5 s, 360 at 9.5 s, so the last beat lands back on the opening framing with the vessel turned a full circle.

The water level rises between beats, not inside one. `fill` is a build-time field, so the scene carries three water bodies in the lower bulb, one per level, and each is parked far outside the camera's far plane except during its own beat; the switch happens inside a thousandth of a second at the cut, where no rendered frame can see it. The boat's translation track steps to each level at the same cut. A continuous rise inside one shot would need an animatable `fill`, which this version does not have.

## Checkpoints

```bash
tramavelo scene build examples/procedural/sailboat-hourglass.json --output /tmp/hourglass.glb

# opening (low water)
tramavelo render /tmp/hourglass.glb --output /tmp/hg-opening.png \
  --frame 24 --fps 24 --size 720x1280 --quality max --camera opening

# close-up (middle water, the boat)
tramavelo render /tmp/hourglass.glb --output /tmp/hg-close.png \
  --frame 78 --fps 24 --size 720x1280 --quality max --camera close

# middle of the turn (high water, 90 degrees)
tramavelo render /tmp/hourglass.glb --output /tmp/hg-turn.png \
  --frame 144 --fps 24 --size 720x1280 --quality max --camera opening

# return to the opening framing (high water, 360 degrees)
tramavelo render /tmp/hourglass.glb --output /tmp/hg-return.png \
  --frame 216 --fps 24 --size 720x1280 --quality max --camera opening
```

## The short clip

The renderer takes one camera per pass, so the three camera setups are rendered as three runs and joined:

```bash
tramavelo render /tmp/hourglass.glb --output /tmp/hg-a --frames 0..=47   --fps 24 --size 720x1280 --quality max --camera opening
tramavelo render /tmp/hourglass.glb --output /tmp/hg-b --frames 48..=107 --fps 24 --size 720x1280 --quality max --camera close
tramavelo render /tmp/hourglass.glb --output /tmp/hg-c --frames 108..=227 --fps 24 --size 720x1280 --quality max --camera opening

tramavelo video /tmp/hg-a --output /tmp/hg-a.mp4 --fps 24
tramavelo video /tmp/hg-b --output /tmp/hg-b.mp4 --fps 24
tramavelo video /tmp/hg-c --output /tmp/hg-c.mp4 --fps 24
printf "file '/tmp/hg-a.mp4'\nfile '/tmp/hg-b.mp4'\nfile '/tmp/hg-c.mp4'\n" > /tmp/hg-list.txt
ffmpeg -f concat -safe 0 -i /tmp/hg-list.txt -c copy /tmp/sailboat-hourglass.mp4
```

Keep the clip opt-in: it is 228 frames and takes about eleven minutes of CPU at the settings below. The checkpoint frames are the regression-sized work.

## Measured baseline

Sandbox CPU, 720x1280, `--quality max`, one frame each. The control is a primitive-only scene with the same cameras, lights, materials by eye and keyframe times: cones and cylinders for the vessel, a cylinder for the water, a box hull. v0.4.0 cannot build the fixture itself, because it has no lathe, water or rim-glass primitives.

| Frame | v0.4.0, control | 0.5.0, control | 0.5.0, fixture |
| --- | --- | --- | --- |
| 24, opening | 260.64 ms | 272.97 ms | 2,774.72 ms |
| 78, close-up | 465.30 ms | 474.12 ms | 11,208.20 ms |
| 144, mid-turn | 257.57 ms | 275.31 ms | 3,073.71 ms |
| 216, return | 264.84 ms | 270.64 ms | 3,090.86 ms |

The control column isolates the renderer: v0.4.0 to 0.5.0 costs 1.9 % to 6.9 % on identical geometry, which is the linear-light base-colour chain and the extra validation. The fixture column is what the scene itself costs: the glass and the water are blended, so the close-up, where they cover the frame, is three to four times the opening.

The fixture builds to 27 nodes, 13 meshes and 528,720 bytes.

## What cannot be matched exactly

- v0.4.0 has no `lathe`, no `water` and no rim-glass extension, so the fixture cannot be built there. The control exists to keep one comparison that both versions can render.
- Neither version has an exposure or tone-map control, so exposure is set by light intensity alone and cannot be matched to a different renderer's filmic curve.
- v0.4.0 has no mip filtering in linear light, so textured detail differs by construction; this fixture has no textures, which keeps that out of the comparison.
- The camera has no depth of field in either version, so the close-up is sharp throughout; a short with shallow focus has to add that in post.

## Review checklist

Look at the checkpoint frames and then at the playback.

- Sail silhouette: the sail reads as a triangle with a clean luff against the mast, and the hull sits in the water rather than on it.
- Wood grain: the base and cap read as turned wood, with the brass ring legible against them.
- Readability through the glass: the boat and the waterline stay readable through the vessel wall, with no milky veil over the whole bulb.
- Moving water highlights: the surface changes between frames 24 and 30 and between 144 and 150; the crests stay off the waterline silhouette.
- Stable depth ordering: no part of the boat or the water shows through the glass in front of it, and the waterline has no ragged edge.
- No framing jumps or clipping through the turn: the vessel stays inside the frame for all 228 frames, and the cap is never cropped.
- Water level: the level at frame 78 is above the opening and below the turn, and the boat sits at each level rather than floating above it.

Do not use a pixel-match score between the fixture and the control as a quality measure: they are different geometry, and the score would only say so.

## Limits

- One clip, four beats, no narration, no captions: the fixture is for the image, not for the edit.
- The water is opaque and the glass is stylized, not refracting; see [water-surfaces.md](water-surfaces.md) and [stylized-glass.md](stylized-glass.md).
- The boat is four primitives. It is a silhouette and a colour, not a model.
